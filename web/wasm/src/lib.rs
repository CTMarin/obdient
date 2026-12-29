use obdient::wire_format::decode_readings;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
pub fn readings_sequence(bytes: &[u8]) -> Result<u16, JsError> {
    Ok(decode_readings(bytes)?.sequence)
}
