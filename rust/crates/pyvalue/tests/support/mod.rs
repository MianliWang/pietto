//! Deterministic case generation and result encoding for the differential test.
//! The wire format matches `tools/oracle_eval.py`.

#![allow(dead_code, missing_docs)]

use pyvalue::json::{Key, Value};
use pyvalue::{PyError, PyInt, PyStr};

/// `json.loads` inputs: documents written by `dumps` under random options,
/// then (most of them) damaged by deletions, insertions and truncation.
pub fn json_documents(rng: &mut Rng, pool: &[f64], n: usize) -> Vec<PyStr> {
    let fixed = [
        "[1,]",
        "{\"a\":1,}",
        "{\"a\":1 ,  }",
        "[1 , ]",
        "",
        " ",
        "[",
        "{",
        "{\"a\"",
        "{\"a\":",
        "{\"a\" 1}",
        "[1 2]",
        "\"\\u00",
        "\"\\u0041",
        "\"\\u0041\"",
        "\"\\x\"",
        "\"ab",
        "\"a\u{1}\"",
        "\u{feff}[]",
        "1.",
        "1e",
        "1e-",
        "1e5",
        "-",
        "-x",
        "01",
        "[-]",
        "NaN",
        "-Infinity",
        "Infinityx",
        "nul",
        "\"\\ud83d\\ude00\"",
        "\"\\ud83d\\u0041\"",
        "\"\\ud83d\\uzz00\"",
        "\"\\ud83d\"",
        "\"\\ud83d\\ude0\"",
        "\"\\ude00\\ud83d\"",
        "1 2",
        "\n\n  x",
        "[1e400]",
        "{\"a\":1,\"a\":2,\"b\":3,\"a\":4}",
        "[1]\u{c}",
        " \t\r\n[ \t\r\n1 \t\r\n] \t\r\n",
        "-0",
        "-0.0e-0",
        "0.5E+2",
        "[true,false,null]",
        "[tru]",
        "{\"\":{}}",
        "{1:2}",
        "\"\\/\\b\\f\\n\\r\\t\\\"\\\\\"",
        "[1.5e]",
        "\"\u{2028}\u{7f}\"",
        "\"\\U0041\"",
        "\"\\u004G\"",
        "{\"a\":1}x",
        "[NaN,Infinity,-Infinity,-Inf]",
    ];
    let mut v: Vec<PyStr> = fixed.iter().map(|&s| PyStr::from(s)).collect();
    v.push(PyStr::from(format!("[{}]", "9".repeat(4300))));
    v.push(PyStr::from(format!("[-{}]", "9".repeat(4301))));
    v.push(PyStr::from(format!("[{}.5]", "9".repeat(5000))));
    v.push(PyStr::from_code_points("\"a\u{0}b\"".chars().map(u32::from).chain([0xD800, 0x22])).unwrap());
    let junk = [
        '[', ']', '{', '}', ',', ':', '"', '\\', 'u', '0', '9', 'e', 'E', '.', '-', '+', ' ', '\n', '\t', '\u{1}', 'n',
        'N', 'I', '\u{e9}',
    ];
    for _ in 0..n {
        let mut budget = 30;
        let tree = random_value(rng, pool, 0, &mut budget, true);
        let opts = pyvalue::json::DumpsOptions {
            ensure_ascii: rng.chance(1, 2),
            sort_keys: false,
            allow_nan: true,
            compact: rng.chance(1, 2),
        };
        let Ok(text) = pyvalue::json::dumps(&tree, &opts) else { continue };
        let mut cps: Vec<u32> = text.code_points().collect();
        for _ in 0..rng.below(4) {
            let at = rng.below(cps.len() as u64 + 1) as usize;
            match rng.below(4) {
                0 if at < cps.len() => {
                    cps.remove(at);
                }
                1 => cps.insert(at, u32::from(*rng.pick(&junk))),
                2 => cps.truncate(at),
                _ => cps.insert(at.min(cps.len()), 0x20),
            }
        }
        v.push(PyStr::from_code_points(cps).unwrap());
    }
    v
}

/// SplitMix64: a fixed, seedable generator, so every run builds the same cases.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
}

pub fn hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter().fold(String::with_capacity(b.len() * 2), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

pub fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

pub fn ok_str(s: &PyStr) -> String {
    format!("={}", hex(s.as_surrogatepass_bytes()))
}
pub fn ok_text(s: &str) -> String {
    format!("={}", hex(s.as_bytes()))
}
pub fn ok_bytes(b: &[u8]) -> String {
    format!("={}", hex(b))
}
pub fn ok_bool(b: bool) -> String {
    if b { "=1".into() } else { "=0".into() }
}
pub fn ok_bits(x: f64) -> String {
    format!("={:016x}", x.to_bits())
}
pub fn ok_list(v: &[PyStr]) -> String {
    let parts: Vec<String> = v.iter().map(|s| hex(s.as_surrogatepass_bytes())).collect();
    format!("={}", parts.join(","))
}
pub fn err(e: &PyError) -> String {
    format!("!{}:{}", e.kind.name(), hex(e.message.as_bytes()))
}
pub fn res<T>(r: Result<T, PyError>, f: impl FnOnce(T) -> String) -> String {
    match r {
        Ok(v) => f(v),
        Err(e) => err(&e),
    }
}

/// Doubles: the named boundaries, their neighbours, and random bit patterns.
pub fn floats(rng: &mut Rng, random: usize) -> Vec<f64> {
    let mut v = vec![
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.1,
        0.5,
        1e16,
        1e15,
        1e17,
        9_999_999_999_999_998.0,
        1e-4,
        1e-5,
        0.000_099_999_999_999_999_99,
        5e-324,
        -5e-324,
        2.225_073_858_507_201e-308,
        2.225_073_858_507_201_4e-308,
        f64::MAX,
        f64::MIN,
        f64::EPSILON,
        9_007_199_254_740_992.0,
        9_007_199_254_740_993.0,
        123_456_789_012_345_680.0,
        1e22,
        1e23,
        1e300,
        1.7976931348623157e308,
        f64::NAN,
        -f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::from_bits(0x7FF0_0000_0000_0001),
        f64::from_bits(0xFFF8_0000_0000_0001),
        0.3,
        2.0 / 3.0,
        100.0,
        1234.5,
    ];
    for e in -330..=310 {
        let p: f64 = format!("1e{e}").parse().unwrap();
        v.extend([p, -p, f64::from_bits(p.to_bits().wrapping_add(1)), f64::from_bits(p.to_bits().wrapping_sub(1))]);
        v.push(format!("9.999999999999999e{e}").parse().unwrap());
    }
    // 2^k for k in -1075..=1024 by exact doubling: `powi` is platform-dependent (x86-64 MSVC
    // lowers it to `pow`, the others to repeated squaring, which gives 0 below 2^-1023).
    v.push(0.0);
    let mut p = f64::from_bits(1);
    for _ in -1074..=1024 {
        v.push(p);
        p *= 2.0;
    }
    for _ in 0..random {
        let x = match rng.below(4) {
            0 => f64::from_bits(rng.next_u64()),
            1 => f64::from_bits(rng.next_u64() & 0x800F_FFFF_FFFF_FFFF), // subnormal
            2 => (rng.below(2_000_000) as f64 - 1e6) / [1.0, 10.0, 100.0, 1e3, 1e6][rng.below(5) as usize],
            _ => f64::from_bits((0x3EE0_0000_0000_0000 + rng.below(0x0090_0000_0000_0000)) ^ (rng.below(2) << 63)),
        };
        v.push(x);
    }
    v
}

/// `float.fromhex` inputs: canonical forms of random doubles and mutations.
pub fn hex_strings(rng: &mut Rng, n: usize) -> Vec<PyStr> {
    let fixed = [
        "0x1p0",
        "1",
        "0",
        "-0x0p0",
        "0x.8",
        "0x1.",
        "0x.p1",
        ".",
        "",
        " ",
        "0x",
        "0x1p",
        "0x1p+",
        "0x1p-",
        "inf",
        "-Infinity",
        "iNfInItY",
        "nan",
        "-nan",
        "+inf ",
        " infinit",
        "0x1p-1074",
        "0x1p-1075",
        "0x1.0000000000001p-1075",
        "0x1.8p-1075",
        "0x1p-1076",
        "0x1.fffffffffffff8p1023",
        "0x1.fffffffffffff7p1023",
        "0x1p1024",
        "0x1fffffffffffffp971",
        "0x0.00000000000008p-1022",
        "0X1P1",
        "0x1p99999999999999999999",
        "0x1p-99999999999999999999",
        "0x0p99999999999999999999",
        "1p1",
        "0x1q",
        "0x1p1x",
        "0x1\u{0}",
        "\u{a0}0x1p1",
        "0x1p1\u{2003}",
        "\u{663}",
        "0x1_0p1",
        "\t\n\x0b\x0c\r0x1p1\r\n",
    ];
    let mut v: Vec<PyStr> = fixed.iter().map(|&s| PyStr::from(s)).collect();
    v.push(PyStr::from_code_points([0x30, 0x78, 0x31, 0xDC80]).unwrap());
    let digits = b"0123456789abcdefABCDEF";
    for _ in 0..n {
        let x = f64::from_bits(rng.next_u64());
        let mut s = pyvalue::float::hex(x);
        match rng.below(10) {
            0 => s = s.to_uppercase(),
            1 => s = s.replace("0x", ""),
            2 => s = format!("  {s}\n"),
            3 => {
                let extra: String = (0..rng.below(20)).map(|_| char::from(*rng.pick(digits))).collect();
                s = s.replacen('p', &format!("{extra}p"), 1);
            }
            4 => {
                let e = rng.below(2300) as i64 - 1150;
                let mant: String = (0..1 + rng.below(18)).map(|_| char::from(*rng.pick(digits))).collect();
                s = format!("0x{}.{}p{e}", char::from(*rng.pick(digits)), mant);
            }
            5 => {
                let zeros = "0".repeat(rng.below(300) as usize);
                s = format!("0x{zeros}1{zeros}p-{}", rng.below(2400));
            }
            6 => {
                let pos = rng.below(s.len() as u64 + 1) as usize;
                let junk = *rng.pick(&['g', '.', 'p', '-', '+', ' ', 'x', '\u{e9}']);
                s.insert(pos, junk);
            }
            _ => {}
        }
        v.push(PyStr::from(s));
    }
    v
}

const POOLS: &[(u32, u32)] = &[
    (0x20, 0x7E),
    (0x20, 0x7E),
    (0x20, 0x7E),
    (0x00, 0x20),
    (0x7F, 0xFF),
    (0x100, 0x2FF),
    (0x370, 0x3FF),
    (0x3A3, 0x3A3),
    (0x300, 0x36F),
    (0x2000, 0x206F),
    (0x3000, 0x303F),
    (0x4E00, 0x4E3F),
    (0xD800, 0xDFFF),
    (0xDC80, 0xDCFF),
    (0xE000, 0xF8FF),
    (0xFFF0, 0xFFFF),
    (0x10000, 0x1FFFF),
    (0x1F600, 0x1F64F),
    (0xE0000, 0xE01EF),
    (0x10FFF0, 0x10FFFF),
    (0x0, 0x10FFFF),
    (0x1C, 0x1F),
    (0x85, 0x85),
    (0x2028, 0x2029),
    (0x130, 0x131),
    (0xDF, 0xDF),
    (0x345, 0x345),
    (0x2BB, 0x2BB),
    (0x660, 0x669),
    (0xFB00, 0xFB06),
];

pub fn random_str(rng: &mut Rng, max_len: u64) -> PyStr {
    let len = rng.below(max_len + 1);
    let pool = *rng.pick(POOLS);
    (0..len)
        .map(|_| {
            let (lo, hi) = if rng.chance(1, 3) { *rng.pick(POOLS) } else { pool };
            lo + rng.below(u64::from(hi - lo + 1)) as u32
        })
        .collect()
}

pub fn strings(rng: &mut Rng, n: usize) -> Vec<PyStr> {
    let fixed: &[&[u32]] = &[
        &[],
        &[0x3A3],
        &[0x41, 0x3A3],
        &[0x41, 0x3A3, 0x41],
        &[0x41, 0x2BB, 0x3A3, 0x2BB],
        &[0x3A3, 0x3A3, 0x3A3],
        &[0x27],
        &[0x22],
        &[0x27, 0x22],
        &[0xD83D, 0xDE00],
        &[0x1F600],
        &[0xDC80, 0xDCFF, 0xD800, 0x61],
        &[0xD800, 0xDC80],
        &[0x61, 0x0D, 0x0A, 0x62, 0x0D],
        &[0x20, 0x85, 0xA0, 0x1680, 0x3000],
        &[0x5F, 0x31],
    ];
    let mut v: Vec<PyStr> = fixed.iter().map(|cps| PyStr::from_code_points(cps.iter().copied()).unwrap()).collect();
    v.extend((0..n).map(|_| random_str(rng, 24)));
    v
}

pub fn byte_strings(rng: &mut Rng, n: usize) -> Vec<Vec<u8>> {
    let frags: &[&[u8]] = &[
        b"a",
        b"\xc3\xa9",
        b"\xe2\x82\xac",
        b"\xf0\x9f\x98\x80",
        b"\x80",
        b"\xbf",
        b"\xc0\x80",
        b"\xc1",
        b"\xc2",
        b"\xe0\x80",
        b"\xe0\xa0",
        b"\xed\xa0\x80",
        b"\xed\x9f\xbf",
        b"\xf0\x80",
        b"\xf0\x90",
        b"\xf0\x90\x80",
        b"\xf4\x90\x80\x80",
        b"\xf4\x8f\xbf\xbf",
        b"\xf5",
        b"\xff",
        b"\xe2\x28\xa1",
        b"\xf0\x28\x8c\x28",
        b"\x00",
    ];
    (0..n).map(|_| (0..rng.below(8)).flat_map(|_| rng.pick(frags).iter().copied()).collect()).collect()
}

fn digit_string(rng: &mut Rng, max: u64) -> String {
    let len = rng.below(max + 1);
    let zeros = rng.chance(1, 3);
    (0..len).map(|_| if zeros && rng.chance(1, 2) { '0' } else { char::from(b'0' + rng.below(10) as u8) }).collect()
}

/// `Decimal((sign, digits, exponent))` inputs, around the 66-digit rounding edge.
pub fn decimal_tuples(rng: &mut Rng, n: usize) -> Vec<(bool, String, i64)> {
    let mut v = vec![
        (false, String::new(), 0),
        (true, "0".to_owned(), 5),
        (true, "000".to_owned(), -3),
        (false, "9".repeat(67), 0),
        (false, format!("{}5", "4".repeat(66)), -10),
        (false, format!("{}5", "3".repeat(66)), 0),
        (false, format!("{}50001", "2".repeat(66)), 0),
        (false, format!("1{}", "0".repeat(80)), -80),
    ];
    for _ in 0..n {
        let max = *rng.pick(&[3, 20, 66, 70, 90]);
        let digits = digit_string(rng, max);
        let exp = match rng.below(4) {
            0 => rng.below(21) as i64 - 10,
            1 => rng.below(201) as i64 - 100,
            2 => -(digits.len() as i64) + rng.below(5) as i64 - 2,
            _ => rng.below(2_000) as i64 - 1_000,
        };
        v.push((rng.chance(1, 2), digits, exp));
    }
    v
}

/// ASCII numeric literals of the `[+-]?(d+(.d*)?|.d+)([eE][+-]?d+)?` subset.
pub fn decimal_literals(rng: &mut Rng, n: usize) -> Vec<String> {
    let mut v: Vec<String> = ["0", "-0", "0.000", ".5", "5.", "1e3", "1E-7", "-0e-9", "123.4500e+2", "+7"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    for _ in 0..n {
        let sign = *rng.pick(&["", "", "-", "+"]);
        let mut int = digit_string(rng, 25);
        let frac = digit_string(rng, 25);
        let dot = rng.chance(2, 3);
        if int.is_empty() && (frac.is_empty() || !dot) {
            int.push('1');
        }
        let mantissa = if dot { format!("{int}.{frac}") } else { int };
        let exp = if rng.chance(1, 3) {
            let e = *rng.pick(&["e", "E"]);
            let s = *rng.pick(&["", "+", "-"]);
            format!("{e}{s}{}", rng.below(400))
        } else {
            String::new()
        };
        v.push(format!("{sign}{mantissa}{exp}"));
    }
    v
}

pub fn ints(rng: &mut Rng, n: usize) -> Vec<(bool, String)> {
    let mut v: Vec<(bool, String)> = ["0", "1", "9223372036854775807", "9223372036854775808", "18446744073709551616"]
        .iter()
        .flat_map(|d| [(false, (*d).to_owned()), (true, (*d).to_owned())])
        .collect();
    for len in [639, 640, 641, 4299, 4300, 4301, 4302, 5000, 14341] {
        v.push((false, "9".repeat(len)));
        v.push((true, format!("1{}", "0".repeat(len - 1))));
    }
    for _ in 0..n {
        let cap = if rng.chance(1, 10) { 4400 } else { 40 };
        let len = 1 + rng.below(cap);
        let mut d: String = (0..len).map(|_| char::from(b'0' + rng.below(10) as u8)).collect();
        if d.starts_with('0') && d.len() > 1 {
            d.replace_range(..1, "1");
        }
        v.push((rng.chance(1, 2), d));
    }
    v
}

fn random_key(rng: &mut Rng, used: &mut Vec<String>, str_only: bool) -> Key {
    loop {
        let (key, id) = match if str_only { 0 } else { rng.below(6) } {
            0 | 1 => {
                let s = random_str(rng, 6);
                let id = format!("s{}", hex(s.as_surrogatepass_bytes()));
                (Key::Str(s), id)
            }
            2 => {
                let k = 1000 + rng.below(1000);
                (Key::Int(PyInt::from(k)), format!("n{k}"))
            }
            3 => {
                let x = *rng.pick(&[f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.5, 1e16 + 0.5, 1e-7]);
                let x = if x == 0.5 { rng.below(500) as f64 + 0.25 } else { x };
                (Key::Float(x), format!("f{}", x.to_bits()))
            }
            4 => {
                let b = rng.chance(1, 2);
                (Key::Bool(b), format!("b{b}"))
            }
            _ => (Key::Null, "null".to_owned()),
        };
        // NaN keys are distinct objects in Python; everything else must be unique.
        if matches!(key, Key::Float(x) if x.is_nan()) || !used.contains(&id) {
            used.push(id);
            return key;
        }
    }
}

pub fn random_value(rng: &mut Rng, pool: &[f64], depth: u32, budget: &mut u32, str_keys: bool) -> Value {
    *budget = budget.saturating_sub(1);
    let container = depth < 6 && *budget > 0 && rng.chance(2, 5);
    if container {
        let n = rng.below(5);
        if rng.chance(1, 2) {
            return Value::Array((0..n).map(|_| random_value(rng, pool, depth + 1, budget, str_keys)).collect());
        }
        let mut used = Vec::new();
        let pairs = (0..n)
            .map(|_| {
                let k = random_key(rng, &mut used, str_keys);
                (k, random_value(rng, pool, depth + 1, budget, str_keys))
            })
            .collect();
        return Value::Object(pairs);
    }
    match rng.below(8) {
        0 => Value::Null,
        1 => Value::Bool(rng.chance(1, 2)),
        2 => Value::Int(if rng.chance(1, 50) {
            PyInt::from_decimal(false, &"7".repeat(4290 + rng.below(20) as usize)).unwrap()
        } else {
            PyInt::from(rng.next_u64() as i64 >> rng.below(64))
        }),
        3 | 4 => Value::Float(*rng.pick(pool)),
        _ => Value::Str(random_str(rng, 10)),
    }
}

/// The prefix tree format `oracle_eval.parse_tree` reads.
pub fn write_tree(v: &Value, out: &mut String) {
    fn scalar_key(k: &Key, out: &mut String) {
        match k {
            Key::Str(s) => write_tree(&Value::Str(s.clone()), out),
            Key::Int(n) => write_tree(&Value::Int(n.clone()), out),
            Key::Float(x) => write_tree(&Value::Float(*x), out),
            Key::Bool(b) => write_tree(&Value::Bool(*b), out),
            Key::Null => out.push('n'),
        }
    }
    let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
    while let Some((v, i)) = stack.pop() {
        match v {
            Value::Null => out.push('n'),
            Value::Bool(b) => out.push(if *b { 't' } else { 'f' }),
            Value::Int(n) => {
                out.push('i');
                out.push_str(&n.decimal_unlimited());
                out.push(';');
            }
            Value::Float(x) => out.push_str(&format!("d{:016x}", x.to_bits())),
            Value::Str(s) => {
                out.push('s');
                out.push_str(&hex(s.as_surrogatepass_bytes()));
                out.push(';');
            }
            Value::Array(items) => {
                if i == 0 {
                    out.push('[');
                }
                if let Some(item) = items.get(i) {
                    stack.push((v, i + 1));
                    stack.push((item, 0));
                } else {
                    out.push(']');
                }
            }
            Value::Object(pairs) => {
                if i == 0 {
                    out.push('{');
                }
                if let Some((k, item)) = pairs.get(i) {
                    scalar_key(k, out);
                    stack.push((v, i + 1));
                    stack.push((item, 0));
                } else {
                    out.push('}');
                }
            }
        }
    }
}

/// Pieces of `int(str)` / `Decimal(str)` input: digits, signs, underscores,
/// ASCII and Unicode whitespace (with `\x1c`, which only Unicode-aware
/// stripping takes), other decimal digits, letters, NUL and a lone surrogate.
const NUMERIC_PIECES: &[&[u32]] = &[
    &[0x30],
    &[0x31],
    &[0x35],
    &[0x39],
    &[0x37, 0x32],
    &[0x5F],
    &[0x5F, 0x5F],
    &[0x2B],
    &[0x2D],
    &[0x20],
    &[0x09],
    &[0x0A],
    &[0x0B],
    &[0x0C],
    &[0x0D],
    &[0x1C],
    &[0x1F],
    &[0xA0],
    &[0x2003],
    &[0x3000],
    &[0x85],
    &[0x663],
    &[0x6F0],
    &[0xFF19],
    &[0x1D7CE],
    &[0x1D7FF],
    &[0x2E],
    &[0x65],
    &[0x45],
    &[0x61],
    &[0x00],
    &[0x7F],
    &[0xD800],
    &[0xB2],
    &[0x2160],
];

pub fn numeric_text(rng: &mut Rng, extra: &[&str]) -> PyStr {
    let mut s = PyStr::new();
    for _ in 0..rng.below(9) {
        if !extra.is_empty() && rng.chance(1, 4) {
            s.push_str(rng.pick(extra));
        } else {
            for &cp in *rng.pick(NUMERIC_PIECES) {
                s.push(cp);
            }
        }
    }
    s
}

pub fn int_texts(rng: &mut Rng, n: usize) -> Vec<PyStr> {
    let mut v: Vec<PyStr> =
        [" -1_0\n", "007", "+0", "-0", "1__0", "_1", "1_", "", " ", "- 1", "\u{1c}1", "\u{a0}1\u{3000}"]
            .iter()
            .map(|s| PyStr::from(*s))
            .collect();
    for len in [4299, 4300, 4301, 4302] {
        let digits = "7".repeat(len);
        v.push(PyStr::from(digits.as_str()));
        v.push(PyStr::from(format!(" -{digits} ")));
        v.push(PyStr::from(format!("{digits}\0")));
        v.push(PyStr::from(format!("{digits}x")));
        v.push(PyStr::from(format!("1_{digits}")));
    }
    // every Unicode decimal digit, and a long invalid text for the 200-character repr cut
    v.extend(
        (0x80..0x11_0000)
            .filter(|&cp| pyvalue::unicode::is_decimal(cp))
            .map(|cp| PyStr::from_code_points([0x31, cp]).unwrap()),
    );
    v.push(PyStr::from("9".repeat(300) + "é"));
    v.push(PyStr::from_code_points(std::iter::repeat_n(0xD800, 250)).unwrap());
    v.extend((0..n).map(|_| numeric_text(rng, &["12", "3_4", "-", "1e5"])));
    v
}

pub fn decimal_texts(rng: &mut Rng, n: usize) -> Vec<PyStr> {
    let fixed = [
        "1__0",
        "_1",
        "1_",
        "1_e5",
        "1._5",
        "_",
        "  1 ",
        "\u{1c}1\u{1f}",
        "1\0",
        "NaN_12",
        "Inf_inity",
        "nan0012",
        "snan",
        "-sNaN0",
        "+Infinity",
        "inFINITY",
        "inf",
        "-INF",
        "infinit",
        "nan+1",
        "1e",
        "1e+",
        "e5",
        ".",
        ".5",
        "5.",
        "1E-0",
        "-0",
        "0e-1999999999999999997",
        "0e-1999999999999999998",
        "1e999999999999999999",
        "1e1000000000000000000",
        "10e999999999999999998",
        "1e-1999999999999999997",
        "1e-1999999999999999998",
        "12e-1999999999999999998",
        "1e9223372036854775807",
        "1e9223372036854775808",
        "1e-9223372036854775809",
        "1.5e-9223372036854775808",
        "0e99999999999999999999999",
        "0.000e-00000000000000000000000000001",
        "\u{663}.\u{664}",
        "\u{a0} 1",
        "1 2",
        "9.99",
        "1.25",
        "1.35",
        "-0.000",
        "1e70",
        "123",
    ];
    let mut v: Vec<PyStr> = fixed.iter().map(|s| PyStr::from(*s)).collect();
    v.push(PyStr::from("9".repeat(70)));
    v.push(PyStr::from(format!("0.{}5", "0".repeat(70))));
    for text in decimal_literals(rng, n / 2) {
        v.push(PyStr::from(text));
    }
    let extra = ["nan", "sNaN", "Inf", "e-", "E+", ".", "999999", "e999999999999999999", "e-1999999999999999990"];
    v.extend((0..n / 2).map(|_| numeric_text(rng, &extra)));
    v
}

fn push_all(s: &mut PyStr, piece: &str) {
    s.push_str(piece);
}

/// ISO 8601-like texts: date forms (extended, basic, week), separators
/// (surrogate and non-ASCII ones included), time forms with `:`/`.`/`,`,
/// fractions of 1-9 digits and `Z`/`±` offsets, with random breakage.
pub fn iso_texts(rng: &mut Rng, n: usize) -> Vec<PyStr> {
    let years = ["2024", "2020", "0001", "0000", "9999", "1999", "2015", "2026"];
    let edges = ["01", "12", "13", "00", "29", "30", "31", "53", "52", "23", "24", "59", "60", "99", "07"];
    // mostly in range (`below` 13 for date fields, 24 for time fields), sometimes an edge
    let num = |rng: &mut Rng, below: u64| {
        if rng.chance(1, 4) { (*rng.pick(&edges)).to_owned() } else { format!("{:02}", 1 + rng.below(below - 1)) }
    };
    let mut v = Vec::new();
    for _ in 0..n {
        let mut s = PyStr::new();
        let year = *rng.pick(&years);
        let year = if rng.chance(1, 4) { format!("{:04}", rng.below(10_000)) } else { year.to_owned() };
        push_all(&mut s, &year);
        let dash = if rng.chance(2, 3) { "-" } else { "" };
        if rng.chance(1, 4) {
            let week = num(rng, 53);
            push_all(&mut s, &format!("{dash}W{week}"));
            if rng.chance(2, 3) {
                push_all(&mut s, &format!("{dash}{}", rng.below(10)));
            }
        } else {
            let (month, day) = (num(rng, 13), num(rng, 29));
            push_all(&mut s, &format!("{dash}{month}{dash}{day}"));
        }
        if rng.chance(3, 4) {
            match rng.below(8) {
                0 => s.push(0xDC80),
                1 => s.push(0xE9),
                2 => s.push(0),
                3 => s.push_str(" "),
                4 => s.push_str("x"),
                _ => s.push_str("T"),
            }
            let colon = if rng.chance(3, 4) { ":" } else { "" };
            let hour = num(rng, 24);
            push_all(&mut s, &hour);
            for _ in 0..rng.below(3) {
                let field = num(rng, 60);
                push_all(&mut s, &format!("{colon}{field}"));
            }
            if rng.chance(1, 2) {
                let mark = *rng.pick(&[".", ",", ""]);
                let digits: String = (0..rng.below(10)).map(|_| char::from(b'0' + rng.below(10) as u8)).collect();
                push_all(&mut s, &format!("{mark}{digits}"));
            }
            if rng.chance(1, 2) {
                match rng.below(4) {
                    0 => push_all(&mut s, "Z"),
                    _ => {
                        push_all(&mut s, rng.pick(&["+", "-"]));
                        let hour = num(rng, 24);
                        push_all(&mut s, &hour);
                        for _ in 0..rng.below(3) {
                            let field = num(rng, 60);
                            push_all(&mut s, &format!("{colon}{field}"));
                        }
                        if rng.chance(1, 4) {
                            push_all(&mut s, &format!(".{}", rng.below(1_000_000)));
                        }
                    }
                }
            }
        }
        if rng.chance(1, 8) {
            let mut cps: Vec<u32> = s.code_points().collect();
            let k = rng.below(cps.len() as u64 + 1) as usize;
            match rng.below(3) {
                0 if k < cps.len() => {
                    cps.remove(k);
                }
                _ => cps.insert(k, *rng.pick(&[0x30, 0x3A, 0x2D, 0x57, 0x5A, 0x2B, 0x2E, 0x20, 0xD800])),
            }
            s = PyStr::from_code_points(cps).unwrap();
        }
        v.push(s);
    }
    v
}

/// `UUID(text)` inputs: 32 hex digits with hyphens, braces, `urn:uuid:`,
/// upper case, and the characters `int(_, 16)` also takes or rejects.
pub fn uuid_texts(rng: &mut Rng, n: usize) -> Vec<PyStr> {
    let mut v = Vec::new();
    for _ in 0..n {
        let mut cps: Vec<u32> = (0..32).map(|_| u32::from(b"0123456789abcdefABCDEF"[rng.below(22) as usize])).collect();
        if rng.chance(1, 2) {
            for k in [20, 16, 12, 8] {
                cps.insert(k, 0x2D);
            }
        }
        for _ in 0..rng.below(3) {
            let k = rng.below(cps.len() as u64 + 1) as usize;
            let c = *rng.pick(&[0x2D, 0x7B, 0x7D, 0x20, 0x5F, 0x2B, 0x2D, 0x30, 0x663, 0xA0, 0x67, 0xD800, 0x00]);
            if rng.chance(1, 2) && k < cps.len() {
                cps[k] = c;
            } else {
                cps.insert(k, c);
            }
        }
        if rng.chance(1, 3) {
            cps.remove(rng.below(cps.len() as u64) as usize);
        }
        let mut s = PyStr::new();
        s.push_str(rng.pick(&["", "", "{", "urn:uuid:", "uuid:", "{urn:", "{{"]));
        for c in cps {
            s.push(c);
        }
        s.push_str(rng.pick(&["", "", "}", "}}"]));
        v.push(s);
    }
    v
}

/// Path texts from components, roots, `.`/`..`, repeated slashes and
/// characters that order around `/` (`-`, `.`, `0`).
pub fn path_texts(rng: &mut Rng, n: usize) -> Vec<PyStr> {
    let parts: &[&[u32]] = &[
        &[],
        &[0x2E],
        &[0x2E, 0x2E],
        &[0x61],
        &[0x62],
        &[0x61, 0x2D, 0x62],
        &[0x61, 0x2E, 0x70, 0x79],
        &[0x2D],
        &[0x30],
        &[0xE9],
        &[0xDC80],
        &[0x41, 0x5F, 0x31],
        &[0x20],
        &[0x5C],
    ];
    (0..n)
        .map(|_| {
            let mut s = PyStr::new();
            s.push_str(rng.pick(&["", "", "", "/", "//", "///", "./"]));
            for k in 0..rng.below(5) {
                if k > 0 {
                    s.push_str(rng.pick(&["/", "/", "//"]));
                }
                for &c in *rng.pick(parts) {
                    s.push(c);
                }
            }
            if rng.chance(1, 5) {
                s.push_str("/");
            }
            s
        })
        .collect()
}
