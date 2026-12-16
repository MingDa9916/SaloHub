use hidapi::{HidApi, HidDevice};

const VENDOR: u16 = 0x109b;
const PRODUCT: u16 = 0x3834;

pub struct Usb(HidDevice);

impl Usb {
    pub fn open() -> Result<Self, String> {
        crate::macos::input::check_access()?;
        let api = HidApi::new().map_err(|e| format!("无法访问 USB HID：{e}"))?;
        let receiver = api
            .device_list()
            .find(|d| {
                d.vendor_id() == VENDOR && d.product_id() == PRODUCT && d.interface_number() == 2
            })
            .ok_or("找不到 DRF3U65 接收器的 HID 接口，请检查 USB 连接")?;
        // Keep the audio interface under CoreAudio while preventing native HID
        // events from duplicating the app's own remapped keys and pointer.
        api.set_open_exclusive(true);
        receiver
            .open_device(&api)
            .map(Self)
            .map_err(|e| format!("无法接管接收器，请检查「输入监控」权限：{e}"))
    }

    pub fn read(&self, buffer: &mut [u8]) -> Result<usize, String> {
        self.0
            .read_timeout(buffer, 12)
            .map_err(|e| format!("接收器输入中断：{e}"))
    }
}
