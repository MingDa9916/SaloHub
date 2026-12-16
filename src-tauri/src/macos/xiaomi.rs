use crate::bridges::xiaomi::connect::{XiaomiConnection, VOICE_SERVICE_UUID};
use btleplug::{
    api::{Central, Manager as _, Peripheral as _, ScanFilter},
    platform::{Adapter, Manager, Peripheral},
};
use std::time::Duration;
use tokio::sync::OnceCell;
use uuid::Uuid;

static ADAPTER: OnceCell<Adapter> = OnceCell::const_new();
const XIAOMI_VENDOR: u16 = 0x2717;
const XIAOMI_2_PRO: u16 = 0x32b8;

pub fn open_hid() -> Option<hidapi::HidDevice> {
    let api = hidapi::HidApi::new().ok()?;
    let mut matching = api.device_list().filter(|device| {
        device.vendor_id() == XIAOMI_VENDOR && device.product_id() == XIAOMI_2_PRO
    });
    let device = matching.next()?;
    if matching.any(|other| other.path() != device.path()) {
        log::warn!("XIAOMI IOHID found more than one matching device");
        return None;
    }
    api.set_open_exclusive(true);
    match device.open_device(&api) {
        Ok(device) => Some(device),
        Err(e) => {
            log::debug!("XIAOMI IOHID open failed, check Input Monitoring permission: {e}");
            None
        }
    }
}

pub async fn adapter() -> Result<&'static Adapter, String> {
    ADAPTER
        .get_or_try_init(|| async {
            let manager = Manager::new()
                .await
                .map_err(|e| format!("无法访问蓝牙，请检查蓝牙权限：{e}"))?;
            manager.adapters().await.map_err(|e| e.to_string())?
                .into_iter().next().ok_or_else(|| "找不到蓝牙适配器".into())
        })
        .await
}

pub async fn peripheral(id: &str) -> Result<Peripheral, String> {
    adapter().await?.peripherals().await.map_err(|e| e.to_string())?
        .into_iter().find(|device| device.id().to_string() == id)
        .ok_or_else(|| "小米遥控器已离线".into())
}

pub async fn discover(configured: Option<&str>) -> Result<XiaomiConnection, String> {
    let adapter = adapter().await?;
    let service = Uuid::parse_str(VOICE_SERVICE_UUID).map_err(|e| e.to_string())?;
    let known_id = configured.and_then(|id| Uuid::parse_str(id).ok());
    adapter.start_scan(ScanFilter { services: vec![service] }).await
        .map_err(|e| format!("请打开蓝牙并允许 SaloHUb 使用蓝牙：{e}"))?;
    let result = find_remote(adapter, service, known_id).await;
    let _ = adapter.stop_scan().await;
    result
}

async fn find_remote(
    adapter: &Adapter,
    service: Uuid,
    known_id: Option<Uuid>,
) -> Result<XiaomiConnection, String> {
    for _ in 0..20 {
        for device in adapter.peripherals().await.map_err(|e| e.to_string())? {
            let id = device.id().to_string();
            let Some(properties) = device.properties().await.ok().flatten() else { continue };
            let name = properties.local_name.unwrap_or_default();
            let folded = name.to_ascii_lowercase();
            let is_xiaomi = folded.contains("rc003") || folded.contains("mi rc")
                || folded.contains("xiaomi") || name.contains("小米");
            if known_id.is_some_and(|known| Uuid::parse_str(&id).ok() != Some(known))
                || !is_xiaomi || !properties.services.contains(&service)
            {
                continue;
            }
            return Ok(XiaomiConnection {
                name,
                address: id.clone(),
                address_u64: 0,
                atvv_interface_id: id,
            });
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Err("未发现小米蓝牙语音遥控器 2 Pro，请在系统蓝牙中配对或唤醒遥控器".into())
}
