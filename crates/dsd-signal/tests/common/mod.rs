use serde_json::Value;

pub struct Vectors {
    pub cases: Vec<Value>,
    pub bin: Vec<u8>,
}

impl Vectors {
    pub fn load() -> Self {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/");
        let cases =
            serde_json::from_slice(&std::fs::read(format!("{dir}signal.json")).unwrap()).unwrap();
        Vectors {
            cases,
            bin: std::fs::read(format!("{dir}signal.bin")).unwrap(),
        }
    }
    pub fn arr(&self, v: &Value) -> Vec<f64> {
        let off = v["off"].as_u64().unwrap() as usize;
        let len = v["len"].as_u64().unwrap() as usize;
        (0..len)
            .map(|i| f64::from_le_bytes(self.bin[off + 8 * i..off + 8 * i + 8].try_into().unwrap()))
            .collect()
    }
    pub fn inp(&self, c: &Value, k: &str) -> Vec<f64> {
        self.arr(&c["in"][k])
    }
    pub fn out(&self, c: &Value, k: &str) -> Vec<f64> {
        self.arr(&c["out"][k])
    }
    pub fn of<'a>(&'a self, f: &'a str) -> impl Iterator<Item = &'a Value> {
        self.cases.iter().filter(move |c| c["fn"] == f)
    }
}
