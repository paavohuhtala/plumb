//! A binary glTF (`.glb`) writer: accessors over one binary buffer and the container around the
//! JSON the caller assembles.

use serde_json::{Value, json};

const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;
const FLOAT: u32 = 5126;
const UNSIGNED_SHORT: u32 = 5123;
const UNSIGNED_INT: u32 = 5125;

/// The binary buffer and the accessors over it.
#[derive(Default)]
pub struct Buffer {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Buffer {
    fn view(&mut self, bytes: &[u8], target: u32) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        self.views.push(json!({
            "buffer": 0,
            "byteOffset": self.bin.len(),
            "byteLength": bytes.len(),
            "target": target,
        }));
        self.bin.extend_from_slice(bytes);
        self.views.len() - 1
    }

    /// A float attribute of `components` (2 or 3) floats per element, with the bounds POSITION
    /// requires. Returns the accessor's index.
    pub fn floats(&mut self, flat: &[f32], components: usize) -> usize {
        let bytes: Vec<u8> = flat.iter().flat_map(|f| f.to_le_bytes()).collect();
        let view = self.view(&bytes, ARRAY_BUFFER);
        let mut min = vec![f32::INFINITY; components];
        let mut max = vec![f32::NEG_INFINITY; components];
        for v in flat.chunks_exact(components) {
            for (i, &x) in v.iter().enumerate() {
                min[i] = min[i].min(x);
                max[i] = max[i].max(x);
            }
        }
        let mut accessor = json!({
            "bufferView": view,
            "componentType": FLOAT,
            "count": flat.len() / components,
            "type": if components == 3 { "VEC3" } else { "VEC2" },
        });
        if flat.iter().all(|f| f.is_finite()) && !flat.is_empty() {
            accessor["min"] = json!(min);
            accessor["max"] = json!(max);
        }
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    /// Triangle indices, 16-bit when they fit.
    pub fn indices(&mut self, indices: &[u32]) -> usize {
        let wide = indices.iter().any(|&i| i > 0xFFFE);
        let bytes: Vec<u8> = if wide {
            indices.iter().flat_map(|i| i.to_le_bytes()).collect()
        } else {
            indices.iter().flat_map(|&i| (i as u16).to_le_bytes()).collect()
        };
        let view = self.view(&bytes, ELEMENT_ARRAY_BUFFER);
        self.accessors.push(json!({
            "bufferView": view,
            "componentType": if wide { UNSIGNED_INT } else { UNSIGNED_SHORT },
            "count": indices.len(),
            "type": "SCALAR",
        }));
        self.accessors.len() - 1
    }

    /// The container: `root` (the glTF JSON without buffers, views and accessors) with this
    /// buffer's, then the buffer.
    pub fn finish(mut self, mut root: Value) -> Vec<u8> {
        root["bufferViews"] = Value::Array(self.views);
        root["accessors"] = Value::Array(self.accessors);
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        root["buffers"] = json!([{ "byteLength": self.bin.len() }]);
        let mut text = serde_json::to_vec(&root).expect("JSON values serialize");
        while !text.len().is_multiple_of(4) {
            text.push(b' ');
        }
        let total = 12 + 8 + text.len() + 8 + self.bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(text.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&text);
        out.extend_from_slice(&(self.bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&self.bin);
        out
    }
}

/// The JSON and binary chunks of a `.glb`.
pub fn split(glb: &[u8]) -> Option<(Value, &[u8])> {
    if glb.get(..4)? != b"glTF" {
        return None;
    }
    let len = u32::from_le_bytes(glb.get(12..16)?.try_into().ok()?) as usize;
    let json = serde_json::from_slice(glb.get(20..20 + len)?).ok()?;
    let at = 20 + len;
    let bin_len = u32::from_le_bytes(glb.get(at..at + 4)?.try_into().ok()?) as usize;
    Some((json, glb.get(at + 8..at + 8 + bin_len)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_container_with_aligned_chunks() {
        let mut b = Buffer::default();
        let p = b.floats(&[0., 0., 0., 1., 2., 3.], 3);
        let i = b.indices(&[0, 1, 1]);
        let glb = b.finish(json!({"asset": {"version": "2.0"}}));
        assert_eq!(glb.len() % 4, 0);
        assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
        let (json, bin) = split(&glb).unwrap();
        assert_eq!(json["accessors"][p]["max"], json!([1.0, 2.0, 3.0]));
        assert_eq!(json["accessors"][i]["componentType"], UNSIGNED_SHORT);
        assert_eq!(json["buffers"][0]["byteLength"].as_u64().unwrap() as usize, bin.len());
    }

    #[test]
    fn wide_indices_use_32_bits() {
        let mut b = Buffer::default();
        let i = b.indices(&[0, 70000, 1]);
        let (json, _) = split(&b.finish(json!({}))).unwrap();
        assert_eq!(json["accessors"][i]["componentType"], UNSIGNED_INT);
    }
}
