//! OLUA and GLUA (`objLua`, `globalObjLua`): a script name and a Lua 5.0 chunk. See
//! `docs/formats/objlua.md`.

use crate::bin::{Error, Put, Reader, Result};

/// The container both script types share; the resource's type ID tells them apart. There is no
/// 64-byte filename header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Olua {
    /// Always 0 in the game's data.
    pub version: u32,
    /// The name scripts are looked up by, without a terminator.
    pub name: Vec<u8>,
    /// The Lua 5.0 chunk, to the end of the resource; see [`Olua::chunk`].
    pub chunk: Vec<u8>,
}

impl Olua {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let version = r.u32()?;
        let len = r
            .count_i32()
            .map_err(|_| Error::Invalid("negative script name length"))?;
        let name = r.bytes(len)?.to_vec();
        Ok(Self {
            version,
            name,
            chunk: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.name.len() + self.chunk.len());
        out.put_u32(self.version);
        out.put_i32(self.name.len() as i32);
        out.extend_from_slice(&self.name);
        out.extend_from_slice(&self.chunk);
        out
    }

    /// The script name, with bytes that are not UTF-8 replaced.
    pub fn name_lossy(&self) -> String {
        String::from_utf8_lossy(&self.name).into_owned()
    }

    /// The chunk parsed into its function tree.
    pub fn chunk(&self) -> std::result::Result<lua50::Chunk, lua50::Error> {
        lua50::Chunk::read(&self.chunk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let chunk = lua50::Chunk {
            main: lua50::Proto {
                source: Some("=(none)".into()),
                line_defined: 0,
                num_upvalues: 0,
                num_params: 0,
                is_vararg: false,
                max_stack: 2,
                line_info: vec![],
                loc_vars: vec![],
                upvalue_names: vec![],
                constants: vec![],
                protos: vec![],
                code: vec![lua50::Instruction::abc(lua50::OpCode::Return, 0, 1, 0)],
            },
        };
        let mut data = vec![0, 0, 0, 0, 10, 0, 0, 0];
        data.extend_from_slice(b"LotValue\xE4!");
        data.extend_from_slice(&chunk.write());
        data
    }

    #[test]
    fn round_trips_and_exposes_the_chunk() {
        let data = sample();
        let olua = Olua::parse(&data).unwrap();
        assert_eq!(olua.version, 0);
        assert_eq!(olua.name, b"LotValue\xE4!");
        assert_eq!(olua.name_lossy(), "LotValue\u{FFFD}!");
        assert_eq!(olua.to_bytes(), data);
        let chunk = olua.chunk().unwrap();
        assert_eq!(chunk.write(), olua.chunk);
        assert_eq!(chunk.main.code.len(), 1);
    }

    #[test]
    fn rejects_broken_containers() {
        assert!(Olua::parse(&[]).is_err());
        assert!(Olua::parse(&[0; 7]).is_err());
        assert_eq!(
            Olua::parse(&[0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]),
            Err(Error::Invalid("negative script name length"))
        );
        assert!(matches!(
            Olua::parse(&[0, 0, 0, 0, 9, 0, 0, 0, b'a']),
            Err(Error::Truncated { .. })
        ));
    }

    #[test]
    fn a_bad_chunk_is_an_error_of_the_chunk_not_the_container() {
        let mut data = sample();
        data.push(0);
        let olua = Olua::parse(&data).unwrap();
        assert_eq!(olua.to_bytes(), data);
        assert_eq!(olua.chunk().unwrap_err().kind, lua50::ErrorKind::TrailingBytes);
    }

    #[test]
    fn an_empty_name_and_chunk_are_valid() {
        let olua = Olua::parse(&[0; 8]).unwrap();
        assert!(olua.name.is_empty() && olua.chunk.is_empty());
        assert_eq!(olua.to_bytes(), [0; 8]);
    }
}
