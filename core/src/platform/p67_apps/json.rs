// SPDX-License-Identifier: Apache-2.0
//! Read a bounded firmware JSON document without allocating a tree. Members
//! retain their original byte spans so a move can preserve unknown metadata.
use super::{Result, BAD};

#[derive(Clone, Copy)]
pub(super) struct Value<'a>(pub &'a [u8]);

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn byte(&self) -> u8 {
        self.bytes.get(self.pos).copied().unwrap_or(0)
    }
    fn take(&mut self, b: u8) -> bool {
        if self.byte() != b {
            return false;
        }
        self.pos += 1;
        true
    }
    fn eat(&mut self, b: u8) -> Result<()> {
        self.take(b).then_some(()).ok_or(BAD)
    }
    fn space(&mut self) {
        while matches!(self.byte(), b' ' | b'\r' | b'\n' | b'\t') {
            self.pos += 1;
        }
    }
    fn unit(&mut self) -> Result<u32> {
        let mut n = 0;
        for _ in 0..4 {
            n = (n << 4) | (self.byte() as char).to_digit(16).ok_or(BAD)?;
            self.pos += 1;
        }
        Ok(n)
    }
    fn escape(&mut self) -> Result<char> {
        let c = self.byte();
        self.pos += 1;
        Ok(match c {
            b'"' | b'/' | b'\\' => c as char,
            b'b' => '\x08',
            b'f' => '\x0c',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let high = self.unit()?;
                let scalar = if (0xd800..=0xdbff).contains(&high) {
                    self.eat(b'\\')?;
                    self.eat(b'u')?;
                    let low = self.unit()?;
                    if !(0xdc00..=0xdfff).contains(&low) {
                        return Err(BAD);
                    }
                    0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)
                } else {
                    high
                };
                char::from_u32(scalar).ok_or(BAD)?
            }
            _ => return Err(BAD),
        })
    }
    fn string(&mut self) -> Result<Value<'a>> {
        let start = self.pos;
        self.eat(b'"')?;
        loop {
            match self.byte() {
                b'"' => {
                    self.pos += 1;
                    return Ok(Value(&self.bytes[start..self.pos]));
                }
                0..=31 => return Err(BAD),
                b'\\' => {
                    self.pos += 1;
                    self.escape()?;
                }
                _ => self.pos += 1,
            }
        }
    }
    fn digits(&mut self) -> Result<()> {
        let start = self.pos;
        while self.byte().is_ascii_digit() {
            self.pos += 1;
        }
        (start < self.pos).then_some(()).ok_or(BAD)
    }
    fn number(&mut self) -> Result<()> {
        self.take(b'-');
        if !self.take(b'0') {
            self.digits()?;
        }
        if self.take(b'.') {
            self.digits()?;
        }
        if self.take(b'e') || self.take(b'E') {
            if !self.take(b'+') {
                self.take(b'-');
            }
            self.digits()?;
        }
        Ok(())
    }
    fn literal(&mut self, s: &[u8]) -> Result<()> {
        if !self.bytes[self.pos..].starts_with(s) {
            return Err(BAD);
        }
        self.pos += s.len();
        Ok(())
    }
    #[inline(never)]
    fn value(&mut self, depth: u8) -> Result<Value<'a>> {
        if depth > 12 {
            return Err(BAD);
        }
        self.space();
        let start = self.pos;
        match self.byte() {
            b'"' => return self.string(),
            b't' => self.literal(b"true")?,
            b'f' => self.literal(b"false")?,
            b'n' => self.literal(b"null")?,
            b'[' | b'{' => {
                let object = self.byte() == b'{';
                let end = if object { b'}' } else { b']' };
                self.pos += 1;
                self.space();
                if !self.take(end) {
                    loop {
                        if object {
                            self.string()?;
                            self.space();
                            self.eat(b':')?;
                        }
                        self.value(depth + 1)?;
                        self.space();
                        if self.take(end) {
                            break;
                        }
                        self.eat(b',')?;
                        self.space();
                    }
                }
            }
            _ => self.number()?,
        }
        Ok(Value(&self.bytes[start..self.pos]))
    }
}
impl<'a> Value<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        core::str::from_utf8(bytes).map_err(|_| BAD)?;
        let mut r = Reader { bytes, pos: 0 };
        let v = r.value(0)?;
        r.space();
        if r.pos != bytes.len() {
            return Err(BAD);
        }
        Ok(v)
    }
    pub fn offset(self, source: &[u8]) -> usize {
        self.0.as_ptr() as usize - source.as_ptr() as usize
    }
    pub fn boolean(self) -> Result<bool> {
        match self.0 {
            b"true" => Ok(true),
            b"false" => Ok(false),
            _ => Err(BAD),
        }
    }
    /// Returns the decoded length, even if a display label is clipped. Never
    /// accept a clipped identity. A clipped label ends at a UTF-8 boundary.
    pub fn text(self, out: &mut [u8]) -> Result<usize> {
        if self.0.first() != Some(&b'"') || out.is_empty() {
            return Err(BAD);
        }
        out.fill(0);
        let mut r = Reader {
            bytes: self.0,
            pos: 1,
        };
        let mut n = 0;
        while r.pos < r.bytes.len() - 1 {
            if r.take(b'\\') {
                let mut tmp = [0; 4];
                let c = r.escape()?;
                if c.is_control() {
                    return Err(BAD);
                }
                let bytes = c.encode_utf8(&mut tmp).as_bytes();
                if n + bytes.len() < out.len() {
                    out[n..n + bytes.len()].copy_from_slice(bytes);
                }
                n += bytes.len();
            } else {
                if n + 1 < out.len() {
                    out[n] = r.byte();
                }
                r.pos += 1;
                n += 1;
            }
        }
        let end = n.min(out.len() - 1);
        if let Err(e) = core::str::from_utf8(&out[..end]) {
            out[e.valid_up_to()..].fill(0);
        }
        Ok(n)
    }
    pub fn array(self, mut emit: impl FnMut(Value<'a>) -> Result<()>) -> Result<()> {
        let mut r = Reader {
            bytes: self.0,
            pos: 0,
        };
        r.eat(b'[')?;
        r.space();
        if r.take(b']') {
            return Ok(());
        }
        loop {
            emit(r.value(0)?)?;
            r.space();
            if r.take(b']') {
                return Ok(());
            }
            r.eat(b',')?;
        }
    }
    pub fn object(
        self,
        mut emit: impl FnMut(&[u8], Value<'a>, &'a [u8]) -> Result<()>,
    ) -> Result<()> {
        let mut r = Reader {
            bytes: self.0,
            pos: 0,
        };
        r.eat(b'{')?;
        r.space();
        if r.take(b'}') {
            return Ok(());
        }
        loop {
            let start = r.pos;
            let key = r.string()?;
            let mut buf = [0; 32];
            let n = key.text(&mut buf)?;
            r.space();
            r.eat(b':')?;
            let val = r.value(0)?;
            emit(
                if n < buf.len() { &buf[..n] } else { b"" },
                val,
                &self.0[start..r.pos],
            )?;
            r.space();
            if r.take(b'}') {
                return Ok(());
            }
            r.eat(b',')?;
            r.space();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_the_whole_document() {
        for v in [
            "",
            "[1,]",
            "{}{}",
            "truefalse",
            "[null 1]",
            "[01]",
            "-",
            "[2e+]",
            "{a:1}",
            r#""\uD83D""#,
            r#""\uDE00""#,
            r#""\u123""#,
            r#""\x20""#,
            "[[[[[[[[[[[[[0]]]]]]]]]]]]]",
        ] {
            assert!(Value::parse(v.as_bytes()).is_err(), "{v}");
        }
        assert!(Value::parse(br#" {"x": [null,true,false,-2.4e+5,{},[]]}  "#).is_ok());
    }
    #[test]
    fn decoded_labels_and_exact_raw_fields() {
        let input = br#"{"\u0061" : "\u597d\ud83d\ude42!", "obj":{"a":1}}"#;
        let mut cnt = 0;
        Value::parse(input)
            .unwrap()
            .object(|k, v, raw| {
                cnt += 1;
                if k == b"a" {
                    let mut buf = [0; 7];
                    assert_eq!(v.text(&mut buf)?, 8);
                    assert_eq!(&buf[..3], "好".as_bytes());
                    assert_eq!(buf[3], 0);
                    assert_eq!(raw, br#""\u0061" : "\u597d\ud83d\ude42!""#);
                } else {
                    assert_eq!(k, b"obj");
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(cnt, 2);
    }
}
