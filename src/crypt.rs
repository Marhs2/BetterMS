//! 암호가 걸린 Office 파일(MS-OFFCRYPTO)을 푼다. Office 2010부터의 agile과 2007의 standard 방식.

use crate::ooxml::{parse_xml, El, Res};
use aes::cipher::{consts::U16, inout::InOutBuf, BlockDecrypt, BlockEncrypt, BlockSizeUser, KeyInit};
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha384, Sha512};

pub const WRONG: &str = "암호가 맞지 않습니다.";
pub const UNKNOWN: &str = "이 암호 방식은 아직 풀 수 없습니다. Office에서 암호를 풀고 다시 저장해 주세요.";
pub const BROKEN: &str = "파일이 손상되어 열 수 없습니다.";
/// 문서 형식이 허용하는 가장 큰 반복 횟수. Office는 10만 번을 쓴다.
const MAX_SPIN: f64 = 1e7;

type Hash = fn(&[&[u8]]) -> Vec<u8>;

pub fn digest<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
    let mut h = D::new();
    parts.iter().for_each(|p| h.update(p));
    h.finalize().to_vec()
}

fn hash_of(x: &El) -> Res<Hash> {
    Ok(match x.a("hashAlgorithm") {
        Some("SHA1" | "SHA-1") => digest::<Sha1>,
        Some("SHA256") => digest::<Sha256>,
        Some("SHA384") => digest::<Sha384>,
        Some("SHA512") => digest::<Sha512>,
        _ => return Err(UNKNOWN.into()),
    })
}

/// AES 블록을 하나씩 따로 푼다(ECB). 16바이트가 안 되는 끝은 버린다.
fn ecb(key: &[u8], data: &[u8]) -> Res<Vec<u8>> {
    fn run<C: KeyInit + BlockDecrypt + BlockSizeUser<BlockSize = U16>>(key: &[u8], out: &mut [u8]) -> Res<()> {
        C::new_from_slice(key).map_err(|_| BROKEN)?.decrypt_blocks_inout(InOutBuf::from(out).into_chunks().0);
        Ok(())
    }
    let mut out = data[..data.len() & !15].to_vec();
    match key.len() {
        16 => run::<aes::Aes128>(key, &mut out)?,
        24 => run::<aes::Aes192>(key, &mut out)?,
        32 => run::<aes::Aes256>(key, &mut out)?,
        _ => return Err(BROKEN.into()),
    }
    Ok(out)
}

pub fn cbc(key: &[u8], iv: &[u8], data: &[u8]) -> Res<Vec<u8>> {
    let mut out = ecb(key, data)?;
    out.iter_mut().zip(iv.iter().chain(data)).for_each(|(o, p)| *o ^= p);
    Ok(out)
}

/// AES-CBC로 잠근다. 16바이트가 안 되는 끝은 버린다.
pub fn seal(key: &[u8], iv: &[u8], data: &[u8]) -> Res<Vec<u8>> {
    fn run<C: KeyInit + BlockEncrypt + BlockSizeUser<BlockSize = U16>>(key: &[u8], iv: &[u8], out: &mut [u8]) -> Res<()> {
        let (c, mut last) = (C::new_from_slice(key).map_err(|_| BROKEN)?, <[u8; 16]>::try_from(iv).map_err(|_| BROKEN)?);
        for b in out.chunks_exact_mut(16) {
            b.iter_mut().zip(last).for_each(|(b, l)| *b ^= l);
            c.encrypt_block(b.into());
            last.copy_from_slice(b);
        }
        Ok(())
    }
    let mut out = data[..data.len() & !15].to_vec();
    if key.len() == 16 { run::<aes::Aes128>(key, iv, &mut out)? } else { run::<aes::Aes256>(key, iv, &mut out)? }
    Ok(out)
}

/// 16진수로 적은 바이트. 다른 글자는 건너뛰고, 홀수로 끝나면 0을 더한다.
pub fn hexed(s: &[u8]) -> Vec<u8> {
    let l: Vec<u8> = s.iter().filter_map(|c| (*c as char).to_digit(16)).map(|d| d as u8).collect();
    l.chunks(2).map(|c| c[0] << 4 | c.get(1).unwrap_or(&0)).collect()
}

/// 모자란 길이는 규격대로 0x36으로 채운다.
fn fit(mut v: Vec<u8>, n: usize) -> Vec<u8> {
    v.resize(n, 0x36);
    v
}

fn spin(hash: Hash, salt: &[u8], password: &str, n: u32) -> Vec<u8> {
    let password: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
    (0..n).fold(hash(&[salt, &password]), |h, i| hash(&[&i.to_le_bytes(), &h]))
}

/// `info`는 EncryptionInfo, `data`는 EncryptedPackage 흐름이다.
pub fn open(info: &[u8], data: &[u8], password: &str) -> Res<Vec<u8>> {
    let (size, body) = data.split_first_chunk::<8>().ok_or(BROKEN)?;
    let mut out = match info {
        [4, 0, 4, 0, _, _, _, _, xml @ ..] => agile(xml, body, password)?,
        [2..=4, 0, 2, 0, _, _, _, _, rest @ ..] => standard(rest, body, password)?,
        _ => return Err(UNKNOWN.into()),
    };
    out.truncate(u64::from_le_bytes(*size).min(usize::MAX as u64) as usize);
    Ok(out)
}

fn agile(xml: &[u8], body: &[u8], password: &str) -> Res<Vec<u8>> {
    let x = parse_xml(&String::from_utf8_lossy(xml)).map_err(|_| BROKEN)?;
    let data = x.c("keyData").ok_or(BROKEN)?;
    // 인증서로 잠근 열쇠도 같은 이름으로 들어 있다. 암호로 잠근 것에만 반복 횟수가 있다.
    let lock = x.at("keyEncryptors").iter().flat_map(|k| k.cs("keyEncryptor")).filter_map(|k| k.c("encryptedKey")).find(|k| k.a("spinCount").is_some()).ok_or(UNKNOWN)?;
    if [data, lock].iter().any(|e| e.a("cipherAlgorithm") != Some("AES") || e.a("cipherChaining") != Some("ChainingModeCBC")) {
        return Err(UNKNOWN.into());
    }
    let bytes = |e: &El, n: &str| e.a(n).map(base64).ok_or(BROKEN);
    let key_len = |e: &El| match e.a("keyBits") {
        Some("128") => Ok(16),
        Some("192") => Ok(24),
        Some("256") => Ok(32),
        _ => Err(UNKNOWN),
    };

    let (hash, salt) = (hash_of(lock)?, bytes(lock, "saltValue")?);
    let n = lock.num("spinCount").filter(|n| (0.0..=MAX_SPIN).contains(n)).ok_or(BROKEN)?;
    let (base, len) = (spin(hash, &salt, password, n as u32), key_len(lock)?);
    let iv = fit(salt.clone(), 16);
    let part = |name: &str, purpose: u64| cbc(&fit(hash(&[&base, &purpose.to_be_bytes()]), len), &iv, &bytes(lock, name)?);

    let mut input = part("encryptedVerifierHashInput", 0xfea7_d276_3b4b_9e79)?;
    input.truncate(salt.len());
    let sum = hash(&[&input]);
    if !part("encryptedVerifierHashValue", 0xd7aa_0f6d_3061_344e)?.starts_with(&sum) {
        return Err(WRONG.into());
    }
    let mut key = part("encryptedKeyValue", 0x146e_0be7_abac_d0d6)?;
    key.truncate(key_len(data)?);

    let (hash, salt) = (hash_of(data)?, bytes(data, "saltValue")?);
    let mut out = Vec::with_capacity(body.len());
    for (i, b) in body.chunks(4096).enumerate() {
        out.extend(cbc(&key, &fit(hash(&[&salt, &(i as u32).to_le_bytes()]), 16), b)?);
    }
    Ok(out)
}

fn standard(info: &[u8], body: &[u8], password: &str) -> Res<Vec<u8>> {
    let (size, info) = info.split_first_chunk::<4>().ok_or(BROKEN)?;
    let (head, check) = info.split_at_checked(u32::from_le_bytes(*size) as usize).ok_or(BROKEN)?;
    let word = |i: usize| head.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or(BROKEN);
    // 검증 자료: 소금 길이(4) 소금(16) 검증 값(16) 해시 길이(4) 검증 해시(32)
    let check = check.get(..72).ok_or(BROKEN)?;
    let len = match word(8)? {
        0x660e => 16,
        0x660f => 24,
        0x6610 => 32,
        _ => return Err(UNKNOWN.into()),
    };
    let hash = digest::<Sha1>;
    let base = hash(&[&spin(hash, &check[4..20], password, 50_000), &[0; 4]]);
    let half = |pad: u8| {
        let mut b = [pad; 64];
        b.iter_mut().zip(&base).for_each(|(b, h)| *b ^= h);
        hash(&[&b])
    };
    let key = &[half(0x36), half(0x5c)].concat()[..len];
    if !ecb(key, &check[40..72])?.starts_with(&hash(&[&ecb(key, &check[20..36])?])) {
        return Err(WRONG.into());
    }
    ecb(key, body)
}

pub fn base64(s: &str) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (vec![], 0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}
