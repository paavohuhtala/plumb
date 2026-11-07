// The 3D scene of an object: the daemon's glb in game space under one -90 degree turn about X, the game's material
// on every group, a light rig, the tile grid and orbit controls. WebGL through three's WebGLRenderer, with colour
// management and tone mapping off; it renders on demand rather than every frame. This is the viewer's own chunk:
// the app shell never imports it.
import {
  Box3,
  BufferGeometry,
  CompressedTexture,
  CubeTexture,
  Float32BufferAttribute,
  Group,
  LineBasicMaterial,
  LineSegments,
  LinearMipmapLinearFilter,
  LinearSRGBColorSpace,
  Mesh,
  MirroredRepeatWrapping,
  NoColorSpace,
  NoToneMapping,
  PerspectiveCamera,
  RepeatWrapping,
  ClampToEdgeWrapping,
  Scene,
  ShaderMaterial,
  Texture,
  Vector3,
  WebGLRenderer,
  LoadingManager,
  type Material,
  type Wrapping,
  type Object3D,
} from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { KTXLoader } from "three/addons/loaders/KTXLoader.js";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { emptyBounds, fitCamera, gridLines, modelCamera, type Bounds, type ModelCamera } from "./fit";
import { createGameMaterial, setLights, type MaterialTextures } from "./gameMaterial";
import {
  DAYLIGHT_RIG,
  gameToScene,
  sceneToGame,
  shaderLights,
  thumbnailRig,
  THUMBNAIL_VIEW,
  type Rig,
  type ShaderLights,
  type Vec3,
} from "./lighting";
import { helperSpec, lookup, parseMaterial, type Addressing, type MaterialSpec } from "./materialSpec";
import {
  groupShown,
  readModelCamera,
  readModelMaterial,
  standardTextures,
  textureFor,
  type ModelMaterial,
  type TextureRef,
  type TextureSlot,
  type Toggles,
} from "./modelExtras";

export type RigId = Rig["id"];

/** Fetches a texture the model names, with its content type. */
export type FetchTexture = (url: string) => Promise<{ bytes: ArrayBuffer; type: string }>;

/** A transparent pixel: the glTF loader fetches the images named in standard slots itself, without the session
 *  token, so they are answered with this and the real textures are fetched here instead. */
const PLACEHOLDER =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

const WRAP: Record<Addressing, Wrapping> = {
  tile: RepeatWrapping,
  mirror: MirroredRepeatWrapping,
  clamp: ClampToEdgeWrapping,
};

type Slot = { mesh: Mesh; info: ModelMaterial; spec: MaterialSpec };

export class ObjectViewer {
  readonly renderer: WebGLRenderer;
  private readonly scene = new Scene();
  private readonly camera = new PerspectiveCamera(THUMBNAIL_VIEW.fov, 1, 0.01, 1000);
  private readonly controls: OrbitControls;
  private readonly root = new Group();
  private readonly grid = new LineSegments(new BufferGeometry(), new LineBasicMaterial());
  private readonly materials = new Set<ShaderMaterial>();
  private readonly textures = new Map<string, Promise<Texture | undefined>>();
  private slots: Slot[] = [];
  private bounds: Bounds | undefined;
  private own: ModelCamera | undefined;
  private rig: ShaderLights = shaderLights(thumbnailRig());
  private toggles: Toggles = { shadows: false, helpers: false };
  private frame = 0;
  private disposed = false;

  constructor(
    readonly canvas: HTMLCanvasElement,
    private readonly fetchTexture: FetchTexture,
  ) {
    this.renderer = new WebGLRenderer({
      canvas,
      antialias: true,
      alpha: true,
      premultipliedAlpha: false,
      preserveDrawingBuffer: true,
    });
    // The game lights textures as stored: no gamma, no tone curve.
    this.renderer.outputColorSpace = LinearSRGBColorSpace;
    this.renderer.toneMapping = NoToneMapping;
    this.renderer.setClearColor(0x000000, 0);
    this.root.rotation.x = -Math.PI / 2;
    this.root.add(this.grid);
    this.scene.add(this.root);
    this.controls = new OrbitControls(this.camera, canvas);
    this.controls.enableDamping = false;
    this.controls.addEventListener("change", () => this.render());
    this.restyle();
  }

  /** Reads the grid's colour from the page's tokens, which change with the theme. */
  restyle() {
    const line = getComputedStyle(this.canvas).getPropertyValue("--line").trim();
    this.grid.material.color.set(line || "#999999");
    this.render();
  }

  resize(width: number, height: number, pixelRatio = 1) {
    if (this.disposed || width < 1 || height < 1) return;
    this.renderer.setPixelRatio(pixelRatio);
    this.renderer.setSize(width, height, false);
    this.camera.aspect = width / height;
    this.camera.updateProjectionMatrix();
    this.render();
  }

  /** Replaces the model with the glb in `glb`. */
  async show(glb: ArrayBuffer): Promise<void> {
    const manager = new LoadingManager();
    manager.setURLModifier((url) => (url.includes("/api/") ? PLACEHOLDER : url));
    const loader = new GLTFLoader(manager);
    const gltf = await loader.parseAsync(glb, "");
    if (this.disposed) return;
    this.clear();
    const json = gltf.parser.json as Record<string, unknown>;
    const content = gltf.scene;
    this.root.add(content);
    this.root.updateMatrixWorld(true);

    // One game material per glTF material, shared by the groups that use it.
    const built = new Map<Material, Promise<ShaderMaterial | undefined>>();
    const pending: Promise<void>[] = [];
    const meshes: Mesh[] = [];
    content.traverse((o: Object3D) => {
      if ((o as Mesh).isMesh) meshes.push(o as Mesh);
    });
    for (const mesh of meshes) {
      const source = Array.isArray(mesh.material) ? mesh.material[0] : mesh.material;
      const index = gltf.parser.associations.get(source)?.materials;
      const info = readModelMaterial(source.userData);
      if (index !== undefined) info.textures = { ...standardTextures(json, index), ...info.textures };
      // A helper group draws as a flat tint, never as the surface a missing or Null material would make.
      const spec = info.helper ? helperSpec() : parseMaterial(info.type, info.properties);
      if (info.helper) info.textures = {};
      const normals = !!mesh.geometry.getAttribute("normal");
      let made = built.get(source);
      if (!made) {
        made = this.materialFor(info, spec, normals);
        built.set(source, made);
      }
      pending.push(
        made.then((m) => {
          if (m) mesh.material = m;
          else this.setShown(mesh, false);
        }),
      );
      mesh.renderOrder = (info.order ?? spec.order) * 1000 + info.group;
      this.slots.push({ mesh, info, spec });
    }
    await Promise.all(pending);
    if (this.disposed) return;

    this.applyVisibility();
    this.root.updateMatrixWorld(true);
    this.own = readModelCamera((json as { asset?: unknown }).asset);
    this.bounds = this.measure();
    if (this.bounds) this.grid.geometry = lineGeometry(gridLines(this.bounds));
    this.resetCamera();
  }

  /** Shows or hides the drop-shadow groups. */
  setShadows(on: boolean) {
    this.toggles = { ...this.toggles, shadows: on };
    this.applyVisibility();
    this.render();
  }

  /** Shows or hides the helper groups: Null materials, a mirror's volume, groups without a material. */
  setHelpers(on: boolean) {
    this.toggles = { ...this.toggles, helpers: on };
    this.applyVisibility();
    this.render();
  }

  setRig(id: RigId) {
    this.rig = shaderLights(id === "thumbnail" ? thumbnailRig() : DAYLIGHT_RIG);
    for (const m of this.materials) setLights(m, this.rig);
    this.render();
  }

  /** Back to the default view: the game's object thumbnail camera, fitted to the object. */
  resetCamera() {
    const bounds = this.bounds ?? { min: [-0.25, -0.25, 0] as Vec3, max: [0.25, 0.25, 0.5] as Vec3 };
    // A model that names a camera of its own for its thumbnail is framed by it, as the game does.
    const own = this.own && !emptyBounds(bounds) ? modelCamera(this.own, bounds) : undefined;
    const fit = own ?? fitCamera(bounds, this.camera.aspect);
    this.camera.fov = own?.fov ?? THUMBNAIL_VIEW.fov;
    this.camera.near = fit.near;
    this.camera.far = fit.far;
    this.camera.position.set(...gameToScene(fit.position));
    this.camera.updateProjectionMatrix();
    const target = new Vector3(...gameToScene(fit.target));
    this.controls.target.copy(target);
    this.controls.minDistance = fit.distance * 0.1;
    this.controls.maxDistance = fit.distance * 8;
    this.controls.update();
    this.render();
  }

  /** Draws the scene at the next animation frame; several requests make one. */
  render() {
    if (this.disposed || this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      if (!this.disposed) this.renderer.render(this.scene, this.camera);
    });
  }

  dispose() {
    this.disposed = true;
    cancelAnimationFrame(this.frame);
    this.controls.dispose();
    this.clear();
    this.grid.geometry.dispose();
    this.grid.material.dispose();
    this.renderer.dispose();
  }

  private applyVisibility() {
    for (const { mesh, info } of this.slots) this.setShown(mesh, groupShown(info, this.toggles));
  }

  /** Shows or hides one group. A group's node can have others under it, so it hides through its layer, which
   *  the camera doesn't draw, rather than `visible`, which hides everything below it too. */
  private setShown(mesh: Mesh, shown: boolean) {
    mesh.layers.set(shown ? 0 : 1);
  }

  /** The bounds of all the model's groups in game axes, drop-shadow groups included as in the game's thumbnail
   *  camera; hidden groups are not in the slots. */
  private measure(): Bounds | undefined {
    const box = new Box3();
    for (const { mesh } of this.slots) box.union(new Box3().setFromObject(mesh));
    const lo = sceneToGame([box.min.x, box.min.y, box.max.z]);
    const hi = sceneToGame([box.max.x, box.max.y, box.min.z]);
    const bounds: Bounds = { min: lo, max: hi };
    return emptyBounds(bounds) ? undefined : bounds;
  }

  private clear() {
    for (const child of this.root.children.slice()) {
      if (child === this.grid) continue;
      this.root.remove(child);
      child.traverse((o) => (o as Mesh).geometry?.dispose());
    }
    for (const m of this.materials) m.dispose();
    this.materials.clear();
    for (const t of this.textures.values()) void t.then((x) => x?.dispose());
    this.textures.clear();
    this.slots = [];
    this.bounds = undefined;
  }

  private async materialFor(info: ModelMaterial, spec: MaterialSpec, normals: boolean) {
    const textures: MaterialTextures = {};
    const slots: TextureSlot[] = ["base", "normalMap", "specMask", "cutout", "env"];
    await Promise.all(
      slots.map(async (slot) => {
        const ref = textureFor(info, slot);
        if (!ref) return;
        const t = await this.texture(ref, slot === "base" ? spec : undefined);
        if (t) (textures as Record<string, Texture>)[slot] = t;
      }),
    );
    if (this.disposed) return undefined;
    // A texture the material names but the install lacks leaves a plain surface; it draws as mid grey, not white.
    const named = lookup(info.properties)("stdMatBaseTextureName")?.trim();
    const drawn =
      spec.family === "standard" && named && !textures.base
        ? { ...spec, diffCoef: [spec.diffCoef[0] / 2, spec.diffCoef[1] / 2, spec.diffCoef[2] / 2] as const }
        : spec;
    const material = createGameMaterial(drawn, textures, this.rig, normals);
    this.materials.add(material);
    return material;
  }

  /** A texture by its ref, fetched once; a failed fetch is no texture, so the group draws untextured. */
  private texture(ref: TextureRef, spec?: MaterialSpec): Promise<Texture | undefined> {
    // A compressed texture is taken as the daemon stores it where the GPU reads DXT, and as PNG otherwise.
    const url =
      "faces" in ref
        ? undefined
        : ref.ktx && this.renderer.extensions.has("WEBGL_compressed_texture_s3tc")
          ? ref.ktx
          : ref.url;
    const id =
      (url ?? ("faces" in ref ? ref.faces.join("|") : "")) + (spec ? `#${spec.addressingU}${spec.addressingV}` : "");
    let t = this.textures.get(id);
    if (!t) {
      t = (url ? this.flat(url, spec) : this.cube("faces" in ref ? ref.faces : [])).catch((e: unknown) => {
        console.warn("texture failed", id, e);
        return undefined;
      });
      this.textures.set(id, t);
    }
    return t;
  }

  private async flat(url: string, spec?: MaterialSpec): Promise<Texture> {
    const { bytes, type } = await this.fetchTexture(url);
    let texture: Texture;
    if (/ktx/i.test(type)) {
      const parsed = new KTXLoader().parse(bytes, true);
      texture = new CompressedTexture(parsed.mipmaps, parsed.width, parsed.height, parsed.format as never);
      texture.minFilter = LinearMipmapLinearFilter;
    } else {
      const bitmap = await createImageBitmap(new Blob([bytes], { type: type || "image/png" }), {
        premultiplyAlpha: "none",
        colorSpaceConversion: "none",
      });
      texture = new Texture(bitmap);
      texture.generateMipmaps = true;
      texture.minFilter = LinearMipmapLinearFilter;
    }
    texture.flipY = false;
    texture.colorSpace = NoColorSpace;
    texture.anisotropy = this.renderer.capabilities.getMaxAnisotropy();
    texture.wrapS = WRAP[spec?.addressingU ?? "tile"];
    texture.wrapT = WRAP[spec?.addressingV ?? "tile"];
    texture.needsUpdate = true;
    return texture;
  }

  private async cube(urls: string[]): Promise<CubeTexture> {
    const images = await Promise.all(
      urls.map(async (url) => {
        const { bytes, type } = await this.fetchTexture(url);
        return createImageBitmap(new Blob([bytes], { type: type || "image/png" }), {
          premultiplyAlpha: "none",
          colorSpaceConversion: "none",
        });
      }),
    );
    const texture = new CubeTexture(images);
    texture.flipY = false;
    texture.colorSpace = NoColorSpace;
    texture.needsUpdate = true;
    return texture;
  }
}

function lineGeometry(positions: Float32Array): BufferGeometry {
  const g = new BufferGeometry();
  g.setAttribute("position", new Float32BufferAttribute(positions, 3));
  return g;
}
