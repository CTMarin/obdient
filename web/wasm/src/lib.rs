use obdient::{pid::Pid, wire_format};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum MetricKind {
    EngineSpeed,
    VehicleSpeed,
    CoolantTemperature,
    ThrottlePosition,
    FuelTankLevel,
}

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub struct ReadingValue {
    pub kind: MetricKind,
    pub value: f32,
}

#[wasm_bindgen(getter_with_clone)]
pub struct Readings {
    pub sequence: u16,
    pub values: Vec<ReadingValue>,
}

impl From<Pid> for MetricKind {
    fn from(pid: Pid) -> Self {
        match pid {
            Pid::EngineSpeed => MetricKind::EngineSpeed,
            Pid::EngineCoolantTemperature => MetricKind::CoolantTemperature,
            Pid::VehicleSpeed => MetricKind::VehicleSpeed,
            Pid::ThrottlePosition => MetricKind::ThrottlePosition,
            Pid::FuelTankLevel => MetricKind::FuelTankLevel,
        }
    }
}

#[wasm_bindgen]
pub fn decode_readings(bytes: &[u8]) -> Result<Readings, JsError> {
    let message = wire_format::decode_readings(bytes)?;

    let values: Vec<ReadingValue> = message
        .values
        .into_iter()
        .map(|(pid, value)| ReadingValue {
            kind: pid.into(),
            value,
        })
        .collect();

    Ok(Readings {
        sequence: message.sequence,
        values,
    })
}
