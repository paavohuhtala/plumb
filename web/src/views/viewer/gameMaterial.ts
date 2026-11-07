// The game's StandardMaterial as a three.js ShaderMaterial: the GLSL below mirrors lighting.ts term by term. Colour
// management and tone mapping are off, so every value is the stored one. Runs in the viewer's own chunk.
import {
  AddEquation,
  BackSide,
  CustomBlending,
  DoubleSide,
  FrontSide,
  NoBlending,
  OneFactor,
  OneMinusSrcAlphaFactor,
  ShaderMaterial,
  SrcAlphaFactor,
  Vector2,
  Vector3,
  type CubeTexture,
  Texture,
} from "three";
import { gameToScene, type ShaderLights } from "./lighting";
import type { MaterialSpec } from "./materialSpec";

/** The most lights a rig may have; the game's own limit is 8 per pass. */
export const MAX_LIGHTS = 8;

const VERTEX = /* glsl */ `
uniform vec3 uAmbient;
uniform vec3 uLightDir[MAX_LIGHTS];
uniform vec3 uLightColor[MAX_LIGHTS];
uniform int uLightCount;
uniform vec3 uDiffCoef;
uniform vec3 uEmissive;
uniform vec3 uSpecCoef;
uniform float uSpecPower;
uniform vec2 uUvScale;

varying vec2 vUv;
varying vec3 vDiffuse;
varying vec3 vSpec;
varying vec3 vNormal;
varying vec3 vEye;

void main() {
  vUv = uv * uUvScale;
  vec4 world = modelMatrix * vec4(position, 1.0);
  vEye = cameraPosition - world.xyz;
  vNormal = vec3(0.0, 1.0, 0.0);
  vDiffuse = vec3(1.0);
  vSpec = vec3(0.0);
#ifdef LIT
  vec3 n = normalize(mat3(modelMatrix) * normal);
  vNormal = n;
  vec3 toEye = normalize(vEye);
  vec3 r = 2.0 * dot(n, toEye) * n - toEye;
  vec3 sum = uAmbient;
  vec3 spec = vec3(0.0);
  for (int i = 0; i < MAX_LIGHTS; i++) {
    if (i >= uLightCount) break;
    sum += max(dot(n, uLightDir[i]), 0.0) * uLightColor[i];
    if (uSpecPower != 0.0) spec += pow(max(dot(r, uLightDir[i]), 0.0), uSpecPower * 0.4) * uLightColor[i];
  }
  vDiffuse = sum * uDiffCoef + uEmissive;
  vSpec = spec * uSpecCoef;
#endif
  gl_Position = projectionMatrix * viewMatrix * world;
}
`;

const FRAGMENT = /* glsl */ `
uniform vec3 uDiffCoef;
uniform vec3 uEmissive;
uniform vec3 uEnvCoef;
uniform float uAlphaMultiplier;
uniform float uUntexturedAlpha;
uniform float uAlphaRef;
uniform float uSpecPower;
uniform vec3 uAmbient;
uniform vec3 uLightDir[MAX_LIGHTS];
uniform vec3 uLightColor[MAX_LIGHTS];
uniform int uLightCount;
#ifdef USE_BASE
uniform sampler2D uBase;
#endif
#ifdef USE_NORMALMAP
uniform sampler2D uNormalMap;
#endif
#ifdef USE_SPECMASK
uniform sampler2D uSpecMask;
#endif
#ifdef USE_CUTOUT
uniform sampler2D uCutout;
#endif
#ifdef USE_ENV
uniform samplerCube uEnv;
#endif

varying vec2 vUv;
varying vec3 vDiffuse;
varying vec3 vSpec;
varying vec3 vNormal;
varying vec3 vEye;

void main() {
#ifdef USE_CUTOUT
  if (texture2D(uCutout, vUv).a < 0.5) discard;
#endif
  vec4 base = vec4(1.0, 1.0, 1.0, uUntexturedAlpha);
#ifdef USE_BASE
  base = texture2D(uBase, vUv);
#ifdef ALPHA_REPLICATE
  base = vec4(base.r, base.r, base.r, base.r);
#endif
#endif
  base.a *= uAlphaMultiplier;
#ifdef ALPHA_TEST
  if (base.a < uAlphaRef) discard;
#endif

#ifdef LIT
  vec3 diffuse = vDiffuse;
#ifdef USE_NORMALMAP
  // Up to three lights are evaluated per pixel with the normal map, in place of their per-vertex terms.
  vec3 ng = normalize(vNormal);
  // vEye is the eye minus the position, so the position's derivatives are minus its own.
  vec3 dp1 = -dFdx(vEye);
  vec3 dp2 = -dFdy(vEye);
  vec2 duv1 = dFdx(vUv);
  vec2 duv2 = dFdy(vUv);
  vec3 dp2perp = cross(dp2, ng);
  vec3 dp1perp = cross(ng, dp1);
  vec3 t = dp2perp * duv1.x + dp1perp * duv2.x;
  vec3 b = dp2perp * duv1.y + dp1perp * duv2.y;
  float invmax = inversesqrt(max(max(dot(t, t), dot(b, b)), 1e-12));
  vec3 tn = texture2D(uNormalMap, vUv).xyz * 2.0 - 1.0;
  vec3 n = normalize(mat3(t * invmax, b * invmax, ng) * tn);
  for (int i = 0; i < 3; i++) {
    if (i >= uLightCount) break;
    diffuse += (max(dot(n, uLightDir[i]), 0.0) - max(dot(ng, uLightDir[i]), 0.0)) * uLightColor[i] * uDiffCoef;
  }
#endif
  vec3 rgb = base.rgb * diffuse;
#ifdef USE_SPEC
  vec3 spec = vSpec;
#ifdef USE_SPECMASK
  spec *= texture2D(uSpecMask, vUv).rgb;
#endif
  rgb += spec;
#endif
#ifdef USE_ENV
  vec3 toEye = normalize(vEye);
  vec3 nn = normalize(vNormal);
  vec3 r = 2.0 * dot(nn, toEye) * nn - toEye;
  rgb += textureCube(uEnv, vec3(-r.x, r.y, r.z)).rgb * uEnvCoef;
#endif
#else
  vec3 rgb = base.rgb * (uDiffCoef + uEmissive);
#endif
  gl_FragColor = vec4(rgb, base.a);
#ifdef OPAQUE
  gl_FragColor.a = 1.0;
#endif
}
`;

/** The textures a material samples, where it has them. */
export type MaterialTextures = {
  base?: Texture;
  normalMap?: Texture;
  specMask?: Texture;
  cutout?: Texture;
  env?: CubeTexture;
};

const unit = new Texture();

/** The shader material for `spec` with `textures`, lit by `lights`. `normals` says whether the geometry has
 *  normals; without them the material is unlit. */
export function createGameMaterial(
  spec: MaterialSpec,
  textures: MaterialTextures,
  lights: ShaderLights,
  normals: boolean,
): ShaderMaterial {
  const lit = spec.lit && normals;
  const specular = lit && spec.specPower !== 0 && spec.specCoef.some((c) => c !== 0);
  const env = lit && spec.envReflection && !!textures.env && spec.envCoef.some((c) => c !== 0);
  const defines: Record<string, number | string> = { MAX_LIGHTS };
  if (lit) defines.LIT = 1;
  if (specular) defines.USE_SPEC = 1;
  if (specular && textures.specMask) defines.USE_SPECMASK = 1;
  if (lit && textures.normalMap) defines.USE_NORMALMAP = 1;
  if (textures.base) defines.USE_BASE = 1;
  if (textures.base && spec.alphaReplicate) defines.ALPHA_REPLICATE = 1;
  if (textures.cutout) defines.USE_CUTOUT = 1;
  if (env) defines.USE_ENV = 1;
  if (spec.alphaTest) defines.ALPHA_TEST = 1;
  if (spec.alphaMode === "none") defines.OPAQUE = 1;

  const material = new ShaderMaterial({
    vertexShader: VERTEX,
    fragmentShader: FRAGMENT,
    defines,
    uniforms: {
      uAmbient: { value: new Vector3() },
      uLightDir: { value: Array.from({ length: MAX_LIGHTS }, () => new Vector3()) },
      uLightColor: { value: Array.from({ length: MAX_LIGHTS }, () => new Vector3()) },
      uLightCount: { value: 0 },
      uDiffCoef: { value: new Vector3(...spec.diffCoef) },
      uEmissive: { value: new Vector3(...spec.emissive) },
      uSpecCoef: { value: new Vector3(...spec.specCoef) },
      uSpecPower: { value: spec.specPower },
      uEnvCoef: { value: new Vector3(...spec.envCoef) },
      uAlphaMultiplier: { value: spec.alphaMultiplier },
      uUntexturedAlpha: { value: spec.untexturedAlpha },
      uAlphaRef: { value: spec.alphaRef },
      uUvScale: { value: new Vector2(...spec.uvScale) },
      uBase: { value: textures.base ?? unit },
      uNormalMap: { value: textures.normalMap ?? unit },
      uSpecMask: { value: textures.specMask ?? unit },
      uCutout: { value: textures.cutout ?? unit },
      uEnv: { value: textures.env ?? null },
    },
    side: spec.cull === "none" ? DoubleSide : spec.cull === "back" ? BackSide : FrontSide,
  });
  switch (spec.alphaMode) {
    case "none":
      material.blending = NoBlending;
      break;
    case "blend":
    case "additive":
    case "addNoSrcAlphaScale":
      material.transparent = true;
      material.depthWrite = false;
      material.blending = CustomBlending;
      material.blendEquation = AddEquation;
      material.blendSrc = spec.alphaMode === "addNoSrcAlphaScale" ? OneFactor : SrcAlphaFactor;
      material.blendDst = spec.alphaMode === "blend" ? OneMinusSrcAlphaFactor : OneFactor;
      material.blendSrcAlpha = OneFactor;
      material.blendDstAlpha = spec.alphaMode === "blend" ? OneMinusSrcAlphaFactor : OneFactor;
      break;
  }
  setLights(material, lights);
  return material;
}

/** Points a material at a rig's constants, turning its game axes into the scene's. */
export function setLights(material: ShaderMaterial, lights: ShaderLights) {
  const u = material.uniforms;
  (u.uAmbient.value as Vector3).set(...lights.ambient);
  const n = Math.min(lights.directions.length, MAX_LIGHTS);
  for (let i = 0; i < n; i++) {
    (u.uLightDir.value as Vector3[])[i].set(...gameToScene(lights.directions[i]));
    (u.uLightColor.value as Vector3[])[i].set(...lights.colours[i]);
  }
  u.uLightCount.value = n;
}
