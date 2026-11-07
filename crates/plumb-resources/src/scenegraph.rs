//! The scenegraph resources of a 3D model: CRES (the node tree), SHPE (subsets to materials),
//! GMND (geometry node) and GMDC (vertices and triangles), all RCOL containers. [`Rcol`] reads
//! and writes every byte of them, with the layouts in `docs/formats/scenegraph.md`.
//!
//! Strings are .NET style (a 7-bit varint length, then the bytes) and are kept as Latin-1 text:
//! each char is one byte, so any name writes back unchanged. A block of a class this module doesn't
//! know ends the reading: it and everything after it are kept as raw bytes in [`Rcol::tail`].

use crate::bin::{Error, Put, Reader, Result};
use crate::rcol::{net_bytes, put_net};

/// A link from an RCOL to another resource by key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub type_id: u32,
    pub group: u32,
    pub instance: u32,
    /// The high instance word; 0 in the plain link form.
    pub resource: u32,
}

/// A scenegraph resource: its links and blocks. The first block is the resource itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Rcol {
    /// Whether the link list starts with the `0xFFFF0001` marker, whose links carry a resource word.
    pub extended: bool,
    pub links: Vec<Link>,
    /// One type ID per block, as the container lists them.
    pub block_types: Vec<u32>,
    pub blocks: Vec<Block>,
    /// The bytes after the last block read: nothing, unless a block is of an unknown class.
    pub tail: Vec<u8>,
}

/// One block of an RCOL, by its class.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    ResourceNode(ResourceNode),
    TransformNode(TransformNode),
    ShapeRefNode(ShapeRefNode),
    LightRefNode(LightRefNode),
    ViewerRefNode(ViewerRefNode),
    ViewerRefNodeRecursive(ViewerRefNodeRecursive),
    DataListExtension(Extension),
    BoneDataExtension(Extension),
    TagExtension(TagExtension),
    Shape(Shape),
    GeometryNode(GeometryNode),
    Gmdc(Gmdc),
    /// A block of another class, whose body starts [`Rcol::tail`].
    Unknown(String),
}

/// An embedded `cSGResource`: the resource's own name.
#[derive(Debug, Clone, PartialEq)]
pub struct Sgres {
    pub version: u32,
    pub name: String,
}

/// An embedded `cObjectGraphNode`.
#[derive(Debug, Clone, PartialEq)]
pub struct Ogn {
    pub version: u32,
    /// `(enabled, dependent, block index)`.
    pub items: Vec<(u8, u8, u32)>,
    /// The node name, in version 4.
    pub name: Option<String>,
}

/// `cTransformNode`'s body: a node of the tree with a local transform.
#[derive(Debug, Clone, PartialEq)]
pub struct TransformNode {
    pub version: u32,
    pub composition_version: u32,
    pub ogn: Ogn,
    /// `(unknown, block index)` of each child.
    pub children: Vec<(u16, i32)>,
    pub translation: [f32; 3],
    /// Quaternion x, y, z, w.
    pub rotation: [f32; 4],
    /// Index into the GMDC joint list, or [`NO_JOINT`].
    pub joint: i32,
}

pub const NO_JOINT: i32 = 0x7FFF_FFFF;

#[derive(Debug, Clone, PartialEq)]
pub struct ResourceNode {
    pub version: u32,
    pub resource: Sgres,
    pub composition_version: u32,
    pub ogn: Ogn,
    /// `(unknown, v)` of each child; the child's block index is `(v >> 24) & 0xFF`.
    pub children: Vec<(i16, i32)>,
    pub unknown1: i32,
    pub unknown2: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapeRefNode {
    pub version: u32,
    pub renderable_version: u32,
    pub bounded_version: u32,
    pub transform: TransformNode,
    pub kind: i16,
    pub unknown1: i32,
    pub name: String,
    pub unknown2: i32,
    pub unknown3: u8,
    /// `(unknown, index)`: the index selects a SHPE among the container's links.
    pub shapes: Vec<(u16, i32)>,
    pub unknown4: i32,
    pub blend_values: Vec<i32>,
    /// `group::channel` names, in version 21.
    pub blend_names: Vec<String>,
    pub data: Vec<u8>,
    pub unknown5: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LightRefNode {
    pub version: u32,
    pub renderable_version: u32,
    pub bounded_version: u32,
    pub transform: TransformNode,
    pub unknown1: i16,
    pub lights: Vec<String>,
    pub unknown2: u32,
    pub unknown3: u8,
    pub flag: u8,
    pub extra: Option<(u8, u32)>,
    pub unknown4: [u8; 2],
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViewerRefHead {
    pub version: u32,
    pub base_version: u32,
    pub renderable_version: u32,
    pub bounded_version: u32,
    pub transform: TransformNode,
    pub unknown1: i16,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViewerRefNode {
    pub head: ViewerRefHead,
    pub tail: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViewerRefNodeRecursive {
    pub head: ViewerRefHead,
    pub unknown1: i32,
    pub unknown2: i16,
    pub unknown3: String,
    pub tail: [u8; 64],
}

/// A `cDataListExtension` or `cBoneDataExtension`: named lists of data items.
#[derive(Debug, Clone, PartialEq)]
pub struct Extension {
    pub version: u32,
    pub extension_version: u32,
    pub type_code: u8,
    pub body: ExtensionBody,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExtensionBody {
    /// A fixed blob, for type codes below 7.
    Blob(Vec<u8>),
    Named {
        name: String,
        items: Vec<Item>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub name: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i32),
    Float(f32),
    Vec3([f32; 3]),
    Text(String),
    List(Vec<Item>),
    Vec4([f32; 4]),
    Bytes(Vec<u8>),
}

impl Value {
    fn type_code(&self) -> u8 {
        match self {
            Value::Int(_) => 2,
            Value::Float(_) => 3,
            Value::Vec3(_) => 5,
            Value::Text(_) => 6,
            Value::List(_) => 7,
            Value::Vec4(_) => 8,
            Value::Bytes(_) => 9,
        }
    }
}

impl Extension {
    /// The named list `name` (`tsMaterialsMeshName`, `tsDesignModeEnabled`, ...), if this holds it.
    pub fn named(&self, name: &str) -> Option<&[Item]> {
        match &self.body {
            ExtensionBody::Named { name: n, items } if n.eq_ignore_ascii_case(name) => Some(items),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TagExtension {
    pub version: u32,
    pub class: String,
    pub unknown1: u32,
    pub unknown2: u32,
    pub text: String,
}

/// `cShape`: the subsets of a model and their materials.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub version: u32,
    pub resource: Sgres,
    pub referent_version: u32,
    pub ogn: Ogn,
    /// Not in version 6.
    pub lods: Vec<u32>,
    pub items: Vec<ShapeItem>,
    pub parts: Vec<ShapePart>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapeItem {
    pub lod: i32,
    pub flag: u8,
    /// Versions 6 and 7: an `i32` and a `u8` in place of a GMND name.
    pub old: Option<(i32, u8)>,
    /// The GMND's name, with its `_gmnd` suffix (version 8).
    pub gmnd: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapePart {
    /// The GMDC group name.
    pub subset: String,
    /// The TXMT name without `_txmt`.
    pub material: String,
    pub unknown: [u8; 9],
}

/// `cGeometryNode`: the extensions that tell how a model renders. The GMDC is the container's link.
#[derive(Debug, Clone, PartialEq)]
pub struct GeometryNode {
    pub version: u32,
    pub ogn: Ogn,
    pub resource: Sgres,
    /// Version 11 only.
    pub unknown1: Option<i16>,
    pub unknown2: i16,
    pub unknown3: u8,
    /// The block count the node declares; fewer follow when `stopped`.
    pub count: i32,
    pub blocks: Vec<InnerBlock>,
    /// An embedded block of an unknown class (the mesh builders) ended the reading; it starts
    /// [`Rcol::tail`].
    pub stopped: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InnerBlock {
    pub type_id: u32,
    pub block_id: u32,
    pub block: Block,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gmdc {
    pub version: u32,
    pub resource: Sgres,
    pub elements: Vec<Element>,
    pub links: Vec<StreamLink>,
    pub groups: Vec<Group>,
    /// Per joint: rotation x, y, z, w and translation.
    pub transforms: Vec<([f32; 4], [f32; 3])>,
    /// Morph channel `(group, channel)` names.
    pub blend_names: Vec<(String, String)>,
    pub bounding: Hull,
    pub joints: Vec<Hull>,
}

/// One vertex attribute array.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub count: i32,
    pub identity: u32,
    pub repeat: i32,
    pub block_format: u32,
    pub set_format: u32,
    pub data: Vec<u8>,
    pub items: Vec<i32>,
}

pub mod identity {
    pub const VERTEX: u32 = 0x5B83_0781;
    pub const NORMAL: u32 = 0x3B83_078B;
    pub const UV: u32 = 0xBB83_07AB;
    pub const BONE_ASSIGNMENT: u32 = 0xFBD7_0111;
    pub const BONE_WEIGHTS: u32 = 0x3BD7_0105;
    pub const MORPH_VERTEX_DELTA: u32 = 0x5CF2_CFE1;
    pub const MORPH_VERTEX_MAP: u32 = 0xDCF2_CFDC;
}

impl Element {
    /// Floats per value, for the float block formats.
    pub fn components(&self) -> Option<usize> {
        match self.block_format {
            0 => Some(1),
            1 => Some(2),
            2 => Some(3),
            _ => None,
        }
    }

    /// The values as floats, `components` each; empty for a dword format or ragged data.
    pub fn floats(&self) -> Vec<f32> {
        if self.components().is_none() {
            return Vec::new();
        }
        self.data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| f32::from_le_bytes(c))
            .collect()
    }

    /// How many values the element holds.
    pub fn len(&self) -> usize {
        self.components()
            .map_or(self.data.len() / 4, |c| self.data.len() / 4 / c)
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}

/// A vertex stream: the elements a group draws from.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamLink {
    pub elements: Vec<i32>,
    pub size: i32,
    pub active: i32,
    pub aliases: [Vec<i32>; 3],
}

/// One triangle list with one material.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub primitive: u32,
    pub link: i32,
    pub name: String,
    pub faces: Vec<i32>,
    /// Not in version 3.
    pub opacity: Option<u32>,
    /// Not in version 1.
    pub joints: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hull {
    pub vertex_count: i32,
    /// Present when `vertex_count` is positive.
    pub index_count: i32,
    pub vertices: Vec<[f32; 3]>,
    pub indices: Vec<i32>,
}

impl Gmdc {
    /// Whether index lists hold 32-bit values (all versions but 4, which has 16-bit ones).
    pub fn wide(&self) -> bool {
        self.version != 4
    }

    /// A face index as the unsigned number it is.
    pub fn index(&self, v: i32) -> u32 {
        if self.wide() { v as u32 } else { v as u32 & 0xFFFF }
    }
}

// Reading ------------------------------------------------------------------------------------

struct Rd<'a> {
    r: Reader<'a>,
}

impl<'a> Rd<'a> {
    fn string(&mut self) -> Result<String> {
        Ok(net_bytes(&mut self.r, true)?.iter().map(|&b| b as char).collect())
    }

    fn count(&mut self) -> Result<usize> {
        let n = self.r.u32()? as usize;
        if n > self.r.remaining() {
            return Err(Error::Invalid("a count larger than the bytes left"));
        }
        Ok(n)
    }

    /// An embedded block's class name and ID, which must be the class's own.
    fn embedded(&mut self, class: &'static str) -> Result<()> {
        if self.string()? != class {
            return Err(Error::Invalid("an embedded block of another class"));
        }
        if self.r.u32()? != embedded_id(class) {
            return Err(Error::Invalid("an embedded block with an unexpected ID"));
        }
        Ok(())
    }

    /// An embedded block that holds only a version.
    fn simple(&mut self, class: &'static str) -> Result<u32> {
        self.embedded(class)?;
        self.r.u32()
    }

    fn sgres(&mut self) -> Result<Sgres> {
        self.embedded("cSGResource")?;
        Ok(Sgres {
            version: self.r.u32()?,
            name: self.string()?,
        })
    }

    fn ogn(&mut self) -> Result<Ogn> {
        self.embedded("cObjectGraphNode")?;
        let version = self.r.u32()?;
        let n = self.count()?;
        let mut items = Vec::new();
        for _ in 0..n {
            items.push((self.r.u8()?, self.r.u8()?, self.r.u32()?));
        }
        let name = if version == 4 { Some(self.string()?) } else { None };
        Ok(Ogn { version, items, name })
    }

    fn floats<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.r.f32()?;
        }
        Ok(out)
    }

    fn transform_body(&mut self) -> Result<TransformNode> {
        let version = self.r.u32()?;
        let composition_version = self.simple("cCompositionTreeNode")?;
        let ogn = self.ogn()?;
        let n = self.count()?;
        let mut children = Vec::new();
        for _ in 0..n {
            children.push((self.r.u16()?, self.r.i32()?));
        }
        Ok(TransformNode {
            version,
            composition_version,
            ogn,
            children,
            translation: self.floats()?,
            rotation: self.floats()?,
            joint: self.r.i32()?,
        })
    }

    fn embedded_transform(&mut self) -> Result<TransformNode> {
        self.embedded("cTransformNode")?;
        self.transform_body()
    }

    fn int_list(&mut self, wide: bool) -> Result<Vec<i32>> {
        let n = self.r.i32()?;
        let n = usize::try_from(n).map_err(|_| Error::Invalid("negative count"))?;
        let width = if wide { 4 } else { 2 };
        let bytes = self
            .r
            .bytes(n.checked_mul(width).ok_or(Error::Invalid("count overflow"))?)?;
        Ok(if wide {
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&c| i32::from_le_bytes(c))
                .collect()
        } else {
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| i32::from(i16::from_le_bytes(c)))
                .collect()
        })
    }

    fn item(&mut self) -> Result<Item> {
        let code = self.r.u8()?;
        let name = self.string()?;
        let value = match code {
            2 => Value::Int(self.r.i32()?),
            3 => Value::Float(self.r.f32()?),
            5 => Value::Vec3(self.floats()?),
            6 => Value::Text(self.string()?),
            7 => {
                let n = self.count()?;
                Value::List((0..n).map(|_| self.item()).collect::<Result<_>>()?)
            }
            8 => Value::Vec4(self.floats()?),
            9 => {
                let n = self.r.count_i32()?;
                Value::Bytes(self.r.bytes(n)?.to_vec())
            }
            _ => return Err(Error::Invalid("an extension item of an unknown type")),
        };
        Ok(Item { name, value })
    }

    fn extension(&mut self) -> Result<Extension> {
        let version = self.r.u32()?;
        self.string()?; // the embedded class name, "cExtension"
        if self.r.u32()? != embedded_id("cExtension") {
            return Err(Error::Invalid("an embedded block with an unexpected ID"));
        }
        let extension_version = self.r.u32()?;
        let type_code = self.r.u8()?;
        let body = if type_code < 7 {
            let mut size = 16;
            if type_code != 3 || version == 4 {
                size += 15;
            }
            if type_code <= 3 && extension_version == 3 {
                size = if version == 5 { 31 } else { 15 };
            }
            if type_code <= 3 && version == 4 {
                size = 31;
            }
            ExtensionBody::Blob(self.r.bytes(size)?.to_vec())
        } else {
            let name = self.string()?;
            let n = self.count()?;
            ExtensionBody::Named {
                name,
                items: (0..n).map(|_| self.item()).collect::<Result<_>>()?,
            }
        };
        Ok(Extension {
            version,
            extension_version,
            type_code,
            body,
        })
    }

    fn viewer_head(&mut self) -> Result<ViewerRefHead> {
        let version = self.r.u32()?;
        let base_version = self.simple("cViewerRefNodeBase")?;
        let renderable_version = self.simple("cRenderableNode")?;
        let bounded_version = self.simple("cBoundedNode")?;
        let transform = self.embedded_transform()?;
        let unknown1 = self.r.i16()?;
        let n = self.r.count_i32()?;
        if n > self.r.remaining() {
            return Err(Error::Invalid("a count larger than the bytes left"));
        }
        Ok(ViewerRefHead {
            version,
            base_version,
            renderable_version,
            bounded_version,
            transform,
            unknown1,
            names: (0..n).map(|_| self.string()).collect::<Result<_>>()?,
        })
    }

    /// The block of class `class`, or `None` for a class not known.
    fn block(&mut self, class: &str) -> Result<Option<Block>> {
        Ok(Some(match class {
            "cResourceNode" => {
                let version = self.r.u32()?;
                if self.r.u8()? != 1 {
                    return Err(Error::Invalid("a cResourceNode of another type code"));
                }
                let resource = self.sgres()?;
                let composition_version = self.simple("cCompositionTreeNode")?;
                let ogn = self.ogn()?;
                let n = self.r.u8()?;
                let mut children = Vec::new();
                for _ in 0..n {
                    children.push((self.r.i16()?, self.r.i32()?));
                }
                Block::ResourceNode(ResourceNode {
                    version,
                    resource,
                    composition_version,
                    ogn,
                    children,
                    unknown1: self.r.i32()?,
                    unknown2: self.r.i32()?,
                })
            }
            "cTransformNode" => Block::TransformNode(self.transform_body()?),
            "cShapeRefNode" => {
                let version = self.r.u32()?;
                let renderable_version = self.simple("cRenderableNode")?;
                let bounded_version = self.simple("cBoundedNode")?;
                let transform = self.embedded_transform()?;
                let kind = self.r.i16()?;
                let unknown1 = self.r.i32()?;
                let name = self.string()?;
                let unknown2 = self.r.i32()?;
                let unknown3 = self.r.u8()?;
                let n = self.count()?;
                let mut shapes = Vec::new();
                for _ in 0..n {
                    shapes.push((self.r.u16()?, self.r.i32()?));
                }
                let unknown4 = self.r.i32()?;
                let n = self.count()?;
                let blend_values = (0..n).map(|_| self.r.i32()).collect::<Result<Vec<_>>>()?;
                let blend_names = if version == 0x15 {
                    (0..n).map(|_| self.string()).collect::<Result<_>>()?
                } else {
                    Vec::new()
                };
                let len = self.r.count_i32()?;
                let data = self.r.bytes(len)?.to_vec();
                Block::ShapeRefNode(ShapeRefNode {
                    version,
                    renderable_version,
                    bounded_version,
                    transform,
                    kind,
                    unknown1,
                    name,
                    unknown2,
                    unknown3,
                    shapes,
                    unknown4,
                    blend_values,
                    blend_names,
                    data,
                    unknown5: self.r.i32()?,
                })
            }
            "cLightRefNode" => {
                let version = self.r.u32()?;
                let renderable_version = self.simple("cRenderableNode")?;
                let bounded_version = self.simple("cBoundedNode")?;
                let transform = self.embedded_transform()?;
                let unknown1 = self.r.i16()?;
                let n = self.count()?;
                let lights = (0..n).map(|_| self.string()).collect::<Result<_>>()?;
                let unknown2 = self.r.u32()?;
                let unknown3 = self.r.u8()?;
                let flag = self.r.u8()?;
                let extra = if flag != 0 {
                    Some((self.r.u8()?, self.r.u32()?))
                } else {
                    None
                };
                Block::LightRefNode(LightRefNode {
                    version,
                    renderable_version,
                    bounded_version,
                    transform,
                    unknown1,
                    lights,
                    unknown2,
                    unknown3,
                    flag,
                    extra,
                    unknown4: self.r.array()?,
                })
            }
            "cViewerRefNode" => {
                let head = self.viewer_head()?;
                let size = if head.version >= 14 { 0xA1 } else { 0xA0 };
                Block::ViewerRefNode(ViewerRefNode {
                    tail: self.r.bytes(size)?.to_vec(),
                    head,
                })
            }
            "cViewerRefNodeRecursive" => Block::ViewerRefNodeRecursive(ViewerRefNodeRecursive {
                head: self.viewer_head()?,
                unknown1: self.r.i32()?,
                unknown2: self.r.i16()?,
                unknown3: self.string()?,
                tail: self.r.array()?,
            }),
            "cDataListExtension" => Block::DataListExtension(self.extension()?),
            "cBoneDataExtension" => Block::BoneDataExtension(self.extension()?),
            "cTagExtension" => Block::TagExtension(TagExtension {
                version: self.r.u32()?,
                class: self.string()?,
                unknown1: self.r.u32()?,
                unknown2: self.r.u32()?,
                text: self.string()?,
            }),
            "cShape" => {
                let version = self.r.u32()?;
                let resource = self.sgres()?;
                let referent_version = self.simple("cReferentNode")?;
                let ogn = self.ogn()?;
                let mut lods = Vec::new();
                if version != 6 {
                    let n = self.count()?;
                    for _ in 0..n {
                        lods.push(self.r.u32()?);
                    }
                }
                let n = self.count()?;
                let mut items = Vec::new();
                for _ in 0..n {
                    let lod = self.r.i32()?;
                    let flag = self.r.u8()?;
                    let (old, gmnd) = if version == 6 || version == 7 {
                        (Some((self.r.i32()?, self.r.u8()?)), None)
                    } else {
                        (None, Some(self.string()?))
                    };
                    items.push(ShapeItem { lod, flag, old, gmnd });
                }
                let n = self.count()?;
                let mut parts = Vec::new();
                for _ in 0..n {
                    parts.push(ShapePart {
                        subset: self.string()?,
                        material: self.string()?,
                        unknown: self.r.array()?,
                    });
                }
                Block::Shape(Shape {
                    version,
                    resource,
                    referent_version,
                    ogn,
                    lods,
                    items,
                    parts,
                })
            }
            "cGeometryNode" => {
                let version = self.r.u32()?;
                let ogn = self.ogn()?;
                let resource = self.sgres()?;
                let unknown1 = if version == 0x0B { Some(self.r.i16()?) } else { None };
                let (unknown2, unknown3) = if version == 0x0B || version == 0x0C {
                    (self.r.i16()?, self.r.u8()?)
                } else {
                    (0, 0)
                };
                let count = self.r.i32()?;
                let mut node = GeometryNode {
                    version,
                    ogn,
                    resource,
                    unknown1,
                    unknown2,
                    unknown3,
                    count,
                    blocks: Vec::new(),
                    stopped: false,
                };
                for _ in 0..count.max(0) {
                    let at = self.r.pos();
                    let type_id = self.r.u32()?;
                    let class = self.string()?;
                    let block_id = self.r.u32()?;
                    match self.block(&class)? {
                        Some(block) => node.blocks.push(InnerBlock {
                            type_id,
                            block_id,
                            block,
                        }),
                        None => {
                            // Put the reader back at the unknown block, for the tail to hold.
                            self.r.seek(at);
                            node.stopped = true;
                            break;
                        }
                    }
                }
                Block::GeometryNode(node)
            }
            "cGeometryDataContainer" => Block::Gmdc(self.gmdc()?),
            _ => return Ok(None),
        }))
    }

    fn hull(&mut self, wide: bool) -> Result<Hull> {
        let vertex_count = self.r.i32()?;
        if vertex_count <= 0 {
            return Ok(Hull {
                vertex_count,
                index_count: 0,
                vertices: Vec::new(),
                indices: Vec::new(),
            });
        }
        let index_count = self.r.i32()?;
        let n = vertex_count as usize;
        if n.saturating_mul(12) > self.r.remaining() {
            return Err(Error::Invalid("more hull vertices than bytes"));
        }
        let vertices = (0..n).map(|_| self.floats()).collect::<Result<_>>()?;
        let m = usize::try_from(index_count).map_err(|_| Error::Invalid("negative count"))?;
        if m.saturating_mul(2) > self.r.remaining() {
            return Err(Error::Invalid("more hull indices than bytes"));
        }
        let indices = (0..m)
            .map(|_| {
                if wide {
                    self.r.i32()
                } else {
                    self.r.i16().map(i32::from)
                }
            })
            .collect::<Result<_>>()?;
        Ok(Hull {
            vertex_count,
            index_count,
            vertices,
            indices,
        })
    }

    fn gmdc(&mut self) -> Result<Gmdc> {
        let version = self.r.u32()?;
        let resource = self.sgres()?;
        let wide = version != 4;
        let n = self.r.count_i32()?;
        let mut elements = Vec::new();
        for _ in 0..n {
            let count = self.r.i32()?;
            let identity = self.r.u32()?;
            let repeat = self.r.i32()?;
            let block_format = self.r.u32()?;
            let set_format = self.r.u32()?;
            let len = self.r.count_i32()?;
            let data = self.r.bytes(len)?.to_vec();
            elements.push(Element {
                count,
                identity,
                repeat,
                block_format,
                set_format,
                data,
                items: self.int_list(wide)?,
            });
        }
        let n = self.r.count_i32()?;
        let mut links = Vec::new();
        for _ in 0..n {
            links.push(StreamLink {
                elements: self.int_list(wide)?,
                size: self.r.i32()?,
                active: self.r.i32()?,
                aliases: [self.int_list(wide)?, self.int_list(wide)?, self.int_list(wide)?],
            });
        }
        let n = self.r.count_i32()?;
        let mut groups = Vec::new();
        for _ in 0..n {
            let primitive = self.r.u32()?;
            let link = self.r.i32()?;
            let name = self.string()?;
            let faces = self.int_list(wide)?;
            let opacity = if version != 3 { Some(self.r.u32()?) } else { None };
            let joints = if version != 1 { self.int_list(wide)? } else { Vec::new() };
            groups.push(Group {
                primitive,
                link,
                name,
                faces,
                opacity,
                joints,
            });
        }
        let n = self.r.count_i32()?;
        if n.saturating_mul(28) > self.r.remaining() {
            return Err(Error::Invalid("more transforms than bytes"));
        }
        let transforms = (0..n)
            .map(|_| Ok((self.floats()?, self.floats()?)))
            .collect::<Result<_>>()?;
        let n = self.r.count_i32()?;
        if n.saturating_mul(2) > self.r.remaining() {
            return Err(Error::Invalid("more blend names than bytes"));
        }
        let blend_names = (0..n)
            .map(|_| Ok((self.string()?, self.string()?)))
            .collect::<Result<_>>()?;
        let bounding = self.hull(wide)?;
        let n = self.r.count_i32()?;
        if n > self.r.remaining() {
            return Err(Error::Invalid("more joints than bytes"));
        }
        let joints = (0..n).map(|_| self.hull(wide)).collect::<Result<_>>()?;
        Ok(Gmdc {
            version,
            resource,
            elements,
            links,
            groups,
            transforms,
            blend_names,
            bounding,
            joints,
        })
    }
}

impl Rcol {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut rd = Rd { r: Reader::new(data) };
        let mut n = rd.r.u32()?;
        let extended = n == 0xFFFF_0001;
        if extended {
            n = rd.r.u32()?;
        }
        let words = if extended { 16 } else { 12 };
        if (n as usize).saturating_mul(words) > rd.r.remaining() {
            return Err(Error::Invalid("more links than bytes"));
        }
        let mut links = Vec::new();
        for _ in 0..n {
            let group = rd.r.u32()?;
            let instance = rd.r.u32()?;
            let resource = if extended { rd.r.u32()? } else { 0 };
            links.push(Link {
                group,
                instance,
                resource,
                type_id: rd.r.u32()?,
            });
        }
        let count = rd.count()?;
        let block_types = (0..count).map(|_| rd.r.u32()).collect::<Result<Vec<_>>>()?;
        let mut blocks = Vec::new();
        let mut tail = Vec::new();
        for &id in &block_types {
            let at = rd.r.pos();
            let class = rd.string()?;
            if rd.r.u32()? != id {
                return Err(Error::Invalid("a block ID that isn't its listed type"));
            }
            match rd.block(&class)? {
                Some(Block::GeometryNode(node)) if node.stopped => {
                    tail = rd.r.rest();
                    blocks.push(Block::GeometryNode(node));
                    break;
                }
                Some(block) => blocks.push(block),
                None => {
                    blocks.push(Block::Unknown(class));
                    rd.r.seek(at);
                    tail = rd.r.rest();
                    break;
                }
            }
        }
        if tail.is_empty() {
            tail = rd.r.rest();
        }
        Ok(Self {
            extended,
            links,
            block_types,
            blocks,
            tail,
        })
    }

    /// The resource's own name.
    pub fn name(&self) -> Option<&str> {
        Some(match self.blocks.first()? {
            Block::ResourceNode(b) => &b.resource.name,
            Block::Shape(b) => &b.resource.name,
            Block::GeometryNode(b) => &b.resource.name,
            Block::Gmdc(b) => &b.resource.name,
            _ => return None,
        })
    }

    pub fn shape(&self) -> Option<&Shape> {
        self.blocks.iter().find_map(|b| match b {
            Block::Shape(s) => Some(s),
            _ => None,
        })
    }

    pub fn gmdc(&self) -> Option<&Gmdc> {
        self.blocks.iter().find_map(|b| match b {
            Block::Gmdc(s) => Some(s),
            _ => None,
        })
    }

    pub fn geometry_node(&self) -> Option<&GeometryNode> {
        self.blocks.iter().find_map(|b| match b {
            Block::GeometryNode(s) => Some(s),
            _ => None,
        })
    }

    /// Every data-list extension: the top-level ones and those a geometry node embeds.
    pub fn extensions(&self) -> impl Iterator<Item = &Extension> {
        self.blocks.iter().flat_map(|b| {
            let inner: &[InnerBlock] = match b {
                Block::GeometryNode(n) => &n.blocks,
                _ => &[],
            };
            std::iter::once(b)
                .chain(inner.iter().map(|i| &i.block))
                .filter_map(|b| match b {
                    Block::DataListExtension(e) => Some(e),
                    _ => None,
                })
        })
    }

    /// The items of the named list among the extensions (`tsMaterialsMeshName`, ...).
    pub fn extension_items(&self, name: &str) -> Vec<&Item> {
        self.extensions()
            .filter_map(|e| e.named(name))
            .flat_map(<[Item]>::iter)
            .collect()
    }
}

// Writing ------------------------------------------------------------------------------------

fn put_str(out: &mut Vec<u8>, s: &str) {
    let bytes: Vec<u8> = s.chars().map(|c| c as u32 as u8).collect();
    put_net(out, &bytes);
}

/// The ID an embedded block of `class` carries: 0, except for a transform node, which carries
/// its class's ID.
fn embedded_id(class: &str) -> u32 {
    if class == "cTransformNode" { 0x6524_6462 } else { 0 }
}

fn put_embedded(out: &mut Vec<u8>, class: &str) {
    put_str(out, class);
    out.put_u32(embedded_id(class));
}

fn put_simple(out: &mut Vec<u8>, class: &str, version: u32) {
    put_embedded(out, class);
    out.put_u32(version);
}

fn put_sgres(out: &mut Vec<u8>, r: &Sgres) {
    put_embedded(out, "cSGResource");
    out.put_u32(r.version);
    put_str(out, &r.name);
}

fn put_ogn(out: &mut Vec<u8>, o: &Ogn) {
    put_embedded(out, "cObjectGraphNode");
    out.put_u32(o.version);
    out.put_u32(o.items.len() as u32);
    for &(a, b, c) in &o.items {
        out.put_u8(a);
        out.put_u8(b);
        out.put_u32(c);
    }
    if let Some(name) = &o.name {
        put_str(out, name);
    }
}

fn put_floats(out: &mut Vec<u8>, v: &[f32]) {
    for &f in v {
        out.put_f32(f);
    }
}

fn put_transform_body(out: &mut Vec<u8>, t: &TransformNode) {
    out.put_u32(t.version);
    put_simple(out, "cCompositionTreeNode", t.composition_version);
    put_ogn(out, &t.ogn);
    out.put_u32(t.children.len() as u32);
    for &(a, b) in &t.children {
        out.put_u16(a);
        out.put_i32(b);
    }
    put_floats(out, &t.translation);
    put_floats(out, &t.rotation);
    out.put_i32(t.joint);
}

fn put_embedded_transform(out: &mut Vec<u8>, t: &TransformNode) {
    put_embedded(out, "cTransformNode");
    put_transform_body(out, t);
}

fn put_ints(out: &mut Vec<u8>, wide: bool, v: &[i32]) {
    out.put_i32(v.len() as i32);
    for &i in v {
        if wide {
            out.put_i32(i);
        } else {
            out.put_i16(i as i16);
        }
    }
}

fn put_item(out: &mut Vec<u8>, item: &Item) {
    out.put_u8(item.value.type_code());
    put_str(out, &item.name);
    match &item.value {
        Value::Int(v) => out.put_i32(*v),
        Value::Float(v) => out.put_f32(*v),
        Value::Vec3(v) => put_floats(out, v),
        Value::Text(v) => put_str(out, v),
        Value::List(items) => {
            out.put_u32(items.len() as u32);
            for i in items {
                put_item(out, i);
            }
        }
        Value::Vec4(v) => put_floats(out, v),
        Value::Bytes(v) => {
            out.put_i32(v.len() as i32);
            out.extend_from_slice(v);
        }
    }
}

fn put_extension(out: &mut Vec<u8>, e: &Extension) {
    out.put_u32(e.version);
    put_embedded(out, "cExtension");
    out.put_u32(e.extension_version);
    out.put_u8(e.type_code);
    match &e.body {
        ExtensionBody::Blob(b) => out.extend_from_slice(b),
        ExtensionBody::Named { name, items } => {
            put_str(out, name);
            out.put_u32(items.len() as u32);
            for i in items {
                put_item(out, i);
            }
        }
    }
}

fn put_viewer_head(out: &mut Vec<u8>, h: &ViewerRefHead) {
    out.put_u32(h.version);
    put_simple(out, "cViewerRefNodeBase", h.base_version);
    put_simple(out, "cRenderableNode", h.renderable_version);
    put_simple(out, "cBoundedNode", h.bounded_version);
    put_embedded_transform(out, &h.transform);
    out.put_i16(h.unknown1);
    out.put_i32(h.names.len() as i32);
    for n in &h.names {
        put_str(out, n);
    }
}

fn put_hull(out: &mut Vec<u8>, wide: bool, h: &Hull) {
    out.put_i32(h.vertex_count);
    if h.vertex_count > 0 {
        out.put_i32(h.index_count);
        for v in &h.vertices {
            put_floats(out, v);
        }
        for &i in &h.indices {
            if wide {
                out.put_i32(i);
            } else {
                out.put_i16(i as i16);
            }
        }
    }
}

/// The class name of a block.
fn class_of(b: &Block) -> &str {
    match b {
        Block::ResourceNode(_) => "cResourceNode",
        Block::TransformNode(_) => "cTransformNode",
        Block::ShapeRefNode(_) => "cShapeRefNode",
        Block::LightRefNode(_) => "cLightRefNode",
        Block::ViewerRefNode(_) => "cViewerRefNode",
        Block::ViewerRefNodeRecursive(_) => "cViewerRefNodeRecursive",
        Block::DataListExtension(_) => "cDataListExtension",
        Block::BoneDataExtension(_) => "cBoneDataExtension",
        Block::TagExtension(_) => "cTagExtension",
        Block::Shape(_) => "cShape",
        Block::GeometryNode(_) => "cGeometryNode",
        Block::Gmdc(_) => "cGeometryDataContainer",
        Block::Unknown(name) => name,
    }
}

fn put_block(out: &mut Vec<u8>, b: &Block) {
    match b {
        Block::ResourceNode(n) => {
            out.put_u32(n.version);
            out.put_u8(1);
            put_sgres(out, &n.resource);
            put_simple(out, "cCompositionTreeNode", n.composition_version);
            put_ogn(out, &n.ogn);
            out.put_u8(n.children.len() as u8);
            for &(a, v) in &n.children {
                out.put_i16(a);
                out.put_i32(v);
            }
            out.put_i32(n.unknown1);
            out.put_i32(n.unknown2);
        }
        Block::TransformNode(t) => put_transform_body(out, t),
        Block::ShapeRefNode(n) => {
            out.put_u32(n.version);
            put_simple(out, "cRenderableNode", n.renderable_version);
            put_simple(out, "cBoundedNode", n.bounded_version);
            put_embedded_transform(out, &n.transform);
            out.put_i16(n.kind);
            out.put_i32(n.unknown1);
            put_str(out, &n.name);
            out.put_i32(n.unknown2);
            out.put_u8(n.unknown3);
            out.put_u32(n.shapes.len() as u32);
            for &(a, i) in &n.shapes {
                out.put_u16(a);
                out.put_i32(i);
            }
            out.put_i32(n.unknown4);
            out.put_u32(n.blend_values.len() as u32);
            for &v in &n.blend_values {
                out.put_i32(v);
            }
            for name in &n.blend_names {
                put_str(out, name);
            }
            out.put_i32(n.data.len() as i32);
            out.extend_from_slice(&n.data);
            out.put_i32(n.unknown5);
        }
        Block::LightRefNode(n) => {
            out.put_u32(n.version);
            put_simple(out, "cRenderableNode", n.renderable_version);
            put_simple(out, "cBoundedNode", n.bounded_version);
            put_embedded_transform(out, &n.transform);
            out.put_i16(n.unknown1);
            out.put_u32(n.lights.len() as u32);
            for l in &n.lights {
                put_str(out, l);
            }
            out.put_u32(n.unknown2);
            out.put_u8(n.unknown3);
            out.put_u8(n.flag);
            if let Some((a, b)) = n.extra {
                out.put_u8(a);
                out.put_u32(b);
            }
            out.extend_from_slice(&n.unknown4);
        }
        Block::ViewerRefNode(n) => {
            put_viewer_head(out, &n.head);
            out.extend_from_slice(&n.tail);
        }
        Block::ViewerRefNodeRecursive(n) => {
            put_viewer_head(out, &n.head);
            out.put_i32(n.unknown1);
            out.put_i16(n.unknown2);
            put_str(out, &n.unknown3);
            out.extend_from_slice(&n.tail);
        }
        Block::DataListExtension(e) | Block::BoneDataExtension(e) => put_extension(out, e),
        Block::TagExtension(t) => {
            out.put_u32(t.version);
            put_str(out, &t.class);
            out.put_u32(t.unknown1);
            out.put_u32(t.unknown2);
            put_str(out, &t.text);
        }
        Block::Shape(s) => {
            out.put_u32(s.version);
            put_sgres(out, &s.resource);
            put_simple(out, "cReferentNode", s.referent_version);
            put_ogn(out, &s.ogn);
            if s.version != 6 {
                out.put_u32(s.lods.len() as u32);
                for &l in &s.lods {
                    out.put_u32(l);
                }
            }
            out.put_u32(s.items.len() as u32);
            for i in &s.items {
                out.put_i32(i.lod);
                out.put_u8(i.flag);
                if let Some((a, b)) = i.old {
                    out.put_i32(a);
                    out.put_u8(b);
                }
                if let Some(g) = &i.gmnd {
                    put_str(out, g);
                }
            }
            out.put_u32(s.parts.len() as u32);
            for p in &s.parts {
                put_str(out, &p.subset);
                put_str(out, &p.material);
                out.extend_from_slice(&p.unknown);
            }
        }
        Block::GeometryNode(n) => {
            out.put_u32(n.version);
            put_ogn(out, &n.ogn);
            put_sgres(out, &n.resource);
            if let Some(u) = n.unknown1 {
                out.put_i16(u);
            }
            if n.version == 0x0B || n.version == 0x0C {
                out.put_i16(n.unknown2);
                out.put_u8(n.unknown3);
            }
            out.put_i32(n.count);
            for inner in &n.blocks {
                out.put_u32(inner.type_id);
                put_str(out, class_of(&inner.block));
                out.put_u32(inner.block_id);
                put_block(out, &inner.block);
            }
        }
        Block::Gmdc(g) => put_gmdc(out, g),
        Block::Unknown(_) => {}
    }
}

fn put_gmdc(out: &mut Vec<u8>, g: &Gmdc) {
    let wide = g.wide();
    out.put_u32(g.version);
    put_sgres(out, &g.resource);
    out.put_i32(g.elements.len() as i32);
    for e in &g.elements {
        out.put_i32(e.count);
        out.put_u32(e.identity);
        out.put_i32(e.repeat);
        out.put_u32(e.block_format);
        out.put_u32(e.set_format);
        out.put_i32(e.data.len() as i32);
        out.extend_from_slice(&e.data);
        put_ints(out, wide, &e.items);
    }
    out.put_i32(g.links.len() as i32);
    for l in &g.links {
        put_ints(out, wide, &l.elements);
        out.put_i32(l.size);
        out.put_i32(l.active);
        for a in &l.aliases {
            put_ints(out, wide, a);
        }
    }
    out.put_i32(g.groups.len() as i32);
    for grp in &g.groups {
        out.put_u32(grp.primitive);
        out.put_i32(grp.link);
        put_str(out, &grp.name);
        put_ints(out, wide, &grp.faces);
        if let Some(o) = grp.opacity {
            out.put_u32(o);
        }
        if g.version != 1 {
            put_ints(out, wide, &grp.joints);
        }
    }
    out.put_i32(g.transforms.len() as i32);
    for (q, t) in &g.transforms {
        put_floats(out, q);
        put_floats(out, t);
    }
    out.put_i32(g.blend_names.len() as i32);
    for (a, b) in &g.blend_names {
        put_str(out, a);
        put_str(out, b);
    }
    put_hull(out, wide, &g.bounding);
    out.put_i32(g.joints.len() as i32);
    for h in &g.joints {
        put_hull(out, wide, h);
    }
}

impl Rcol {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.extended {
            out.put_u32(0xFFFF_0001);
        }
        out.put_u32(self.links.len() as u32);
        for l in &self.links {
            out.put_u32(l.group);
            out.put_u32(l.instance);
            if self.extended {
                out.put_u32(l.resource);
            }
            out.put_u32(l.type_id);
        }
        out.put_u32(self.block_types.len() as u32);
        for &t in &self.block_types {
            out.put_u32(t);
        }
        for (b, &id) in self.blocks.iter().zip(&self.block_types) {
            if matches!(b, Block::Unknown(_)) {
                break;
            }
            put_str(&mut out, class_of(b));
            out.put_u32(id);
            put_block(&mut out, b);
        }
        out.extend_from_slice(&self.tail);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ogn(name: Option<&str>) -> Ogn {
        Ogn {
            version: if name.is_some() { 4 } else { 3 },
            items: vec![(1, 0, 5)],
            name: name.map(str::to_owned),
        }
    }

    fn tiny_gmdc() -> Vec<u8> {
        let g = Gmdc {
            version: 4,
            resource: Sgres {
                version: 2,
                name: "t_tslocator_gmdc".into(),
            },
            elements: vec![Element {
                count: 3,
                identity: identity::VERTEX,
                repeat: 0,
                block_format: 2,
                set_format: 0,
                data: [0.0f32, 0., 0., 1., 0., 0., 0., 1., 0.]
                    .iter()
                    .flat_map(|f| f.to_le_bytes())
                    .collect(),
                items: vec![],
            }],
            links: vec![StreamLink {
                elements: vec![0],
                size: 3,
                active: 1,
                aliases: [vec![], vec![], vec![]],
            }],
            groups: vec![Group {
                primitive: 2,
                link: 0,
                name: "fabric".into(),
                faces: vec![0, 1, 2],
                opacity: Some(0xFFFF_FFFF),
                joints: vec![],
            }],
            transforms: vec![],
            blend_names: vec![("".into(), "".into())],
            bounding: Hull {
                vertex_count: 0,
                index_count: 0,
                vertices: vec![],
                indices: vec![],
            },
            joints: vec![],
        };
        let rcol = Rcol {
            extended: true,
            links: vec![],
            block_types: vec![0xAC4F_8687],
            blocks: vec![Block::Gmdc(g)],
            tail: vec![],
        };
        rcol.to_bytes()
    }

    #[test]
    fn a_gmdc_writes_back_every_byte() {
        let bytes = tiny_gmdc();
        let rcol = Rcol::parse(&bytes).unwrap();
        assert_eq!(rcol.name(), Some("t_tslocator_gmdc"));
        let g = rcol.gmdc().unwrap();
        assert_eq!(g.groups[0].faces, [0, 1, 2]);
        assert_eq!(g.elements[0].floats().len(), 9);
        assert_eq!(rcol.to_bytes(), bytes);
    }

    #[test]
    fn a_shape_writes_back_every_byte() {
        let shape = Shape {
            version: 8,
            resource: Sgres {
                version: 2,
                name: "t_shpe".into(),
            },
            referent_version: 1,
            ogn: ogn(Some("t")),
            lods: vec![90],
            items: vec![ShapeItem {
                lod: 0,
                flag: 1,
                old: None,
                gmnd: Some("t_tslocator_gmnd".into()),
            }],
            parts: vec![ShapePart {
                subset: "fabric".into(),
                material: "m".into(),
                unknown: [0; 9],
            }],
        };
        let rcol = Rcol {
            extended: true,
            links: vec![Link {
                type_id: 1,
                group: 2,
                instance: 3,
                resource: 4,
            }],
            block_types: vec![0xFC6E_B1F7],
            blocks: vec![Block::Shape(shape)],
            tail: vec![],
        };
        let bytes = rcol.to_bytes();
        assert_eq!(Rcol::parse(&bytes).unwrap(), rcol);
        assert_eq!(Rcol::parse(&bytes).unwrap().to_bytes(), bytes);
    }

    #[test]
    fn unknown_blocks_are_kept_as_a_tail() {
        let mut bytes = Vec::new();
        bytes.put_u32(0);
        bytes.put_u32(1);
        bytes.put_u32(0x1234);
        put_str(&mut bytes, "cSomethingElse");
        bytes.put_u32(0x1234);
        bytes.extend([1, 2, 3]);
        let rcol = Rcol::parse(&bytes).unwrap();
        assert_eq!(rcol.blocks, [Block::Unknown("cSomethingElse".into())]);
        assert_eq!(rcol.to_bytes(), bytes);
    }

    #[test]
    fn rejects_truncation() {
        let bytes = tiny_gmdc();
        assert!(Rcol::parse(&bytes[..bytes.len() - 3]).is_err());
    }
}
