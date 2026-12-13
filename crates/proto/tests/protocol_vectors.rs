use xptera_proto::{
    DeviceCommand, DoMethodCommand, DoMethodPacket, FanTable, KeyboardCommand, LightFrame,
    LightInfo, MemIoPacket, SmiPacket,
};

#[test]
fn encodes_get_ssid_packet() {
    let packet = DoMethodPacket::from_command(DoMethodCommand::GetSsid).encode();
    assert_eq!(&packet[..4], b"BYDL");
    assert_eq!(&packet[4..8], &1u32.to_le_bytes());
    assert!(packet[8..].iter().all(|byte| *byte == 0));
}

#[test]
fn encodes_get_fan_rpm_packets() {
    let cpu = DoMethodPacket::from_command(DoMethodCommand::GetCpuFanRpm).encode();
    assert_eq!(&cpu[..4], b"BYDL");
    assert_eq!(&cpu[4..8], &8u32.to_le_bytes());
    let gpu = DoMethodPacket::from_command(DoMethodCommand::GetGpuFanRpm).encode();
    assert_eq!(&gpu[..4], b"BYDL");
    assert_eq!(&gpu[4..8], &9u32.to_le_bytes());
}

#[test]
fn encodes_ec_index_read() {
    let packet = MemIoPacket::port_read(0x0302, 96).encode();
    assert_eq!(&packet[..4], b"BYDL");
    assert_eq!(&packet[4..8], &0x0302u32.to_le_bytes());
    assert_eq!(packet[12], 1);
    assert_eq!(packet[13], 0);
    assert_eq!(packet[14], 8);
    assert_eq!(packet[15], 96);
}

#[test]
fn encodes_smi_usb_charging_read_and_write() {
    let read = SmiPacket::read(3).encode();
    assert_eq!(&read[4..8], &3u32.to_le_bytes());
    assert_eq!(read[12], 0);
    assert_eq!(read[16], 0);

    let write = SmiPacket::write(3, 0, 1).encode();
    assert_eq!(&write[4..8], &3u32.to_le_bytes());
    assert_eq!(write[12], 1);
    assert_eq!(write[16], 1);
}

#[test]
fn light_info_frame_matches_known_checksum() {
    let frame = LightFrame::new(DeviceCommand::Info.into()).encode();
    assert_eq!(frame[0], 0x06);
    assert_eq!(frame[1], 0x02);
    assert_eq!(frame[6], 0x11);
    assert_eq!(frame[63], 0x13);
}

#[test]
fn key_operation_and_auto_close_frames_match_official() {
    let key_op = LightFrame::key_operation(true, false, false).encode();
    assert_eq!(key_op[0], 0x06);
    assert_eq!(key_op[1], 0x04);
    assert_eq!(key_op[2], 0x01);
    assert_eq!(key_op[6], 0x11);
    assert_eq!(key_op[63], 0x16);

    let sleep = LightFrame::auto_close_timeout(360).encode();
    assert_eq!(sleep[0], 0x06);
    assert_eq!(sleep[1], 0x03);
    assert_eq!(sleep[6], 0x00);
    assert_eq!(&sleep[7..9], &[104, 1]);
    assert_eq!(sleep[63], 108);
}

#[test]
fn parses_light_info_response() {
    let mut raw = [0u8; 64];
    raw[0] = 0x06;
    raw[1] = 0x00;
    raw[2] = 0x17;
    raw[3] = 0x01;
    raw[4] = 0xFF;
    raw[5] = 0x01;
    let info = LightInfo::parse_response(&raw);
    assert_eq!(info.firmware_version, 0x1700);
    assert!(info.enabled);
    assert_eq!(info.brightness_percent, 100);
    assert!(info.win_key_locked);
    assert!(!info.fn_key_locked);
}

#[test]
fn keyboard_command_byte_uses_device_class() {
    let frame = LightFrame::new(KeyboardCommand::Always.into())
        .with_color(0x12, 0x34, 0x56, 0x78)
        .encode();
    assert_eq!(frame[1], 0x12);
    assert_eq!(frame[2], 0x01);
    assert_eq!(&frame[7..11], &[0x12, 0x34, 0x56, 0x78]);
}

#[test]
fn fan_percent_conversion_uses_runtime_limit() {
    assert_eq!(FanTable::speed_percent(50, 5000), 100);
    assert_eq!(FanTable::raw_speed(100, 5000), 50);
    assert_eq!(FanTable::speed_percent(27, 5400), 50);
    assert_eq!(FanTable::raw_speed(50, 5400), 27);
}
