//! `ACPIMethod` wire packets.

pub const MAGIC: [u8; 4] = *b"BYDL";
pub const INPUT_LEN: usize = 24;
pub const FAILURE: u32 = 0x8000_0001;
pub const INVALID_U32: u32 = u32::MAX;
pub const WMI_CLASS_ACPIMETHOD: &str = "ACPIMethod";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcpimethodKind {
    DoMethod,
    MemIo,
    IoPort,
    Smi,
    GetFanTable,
    SetFanTable,
}

impl AcpimethodKind {
    pub const fn method_id(self) -> u8 {
        match self {
            Self::DoMethod => 1,
            Self::MemIo => 2,
            Self::IoPort => 3,
            Self::Smi => 4,
            Self::GetFanTable => 5,
            Self::SetFanTable => 6,
        }
    }

    pub const fn method_name(self) -> &'static str {
        match self {
            Self::DoMethod => "DoMethod",
            Self::MemIo => "MemIO",
            Self::IoPort => "IOPort",
            Self::Smi => "SMI",
            Self::GetFanTable => "GetFantable",
            Self::SetFanTable => "SetFantable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoMethodCommand {
    GetSsid,
    GetEcStatus,
    GetCpuTemperature,
    GetGpuTemperature,
    SetAirplaneMode,
    SetSoundMute,
    GetDgpuStatus,
    GetCpuFanRpm,
    GetGpuFanRpm,
    DisableModeEvent,
    EnableModeEvent,
    NotifyModeEvent,
    DisableCameraEvent,
    EnableCameraEvent,
    NotifyCameraEvent,
    DisableMicrophoneEvent,
    EnableMicrophoneEvent,
    NotifyMicrophoneEvent,
}

impl DoMethodCommand {
    pub const fn code(self) -> u32 {
        match self {
            Self::GetSsid => 1,
            Self::GetEcStatus => 2,
            Self::GetCpuTemperature => 3,
            Self::GetGpuTemperature => 4,
            Self::SetAirplaneMode => 5,
            Self::SetSoundMute => 6,
            Self::GetDgpuStatus => 7,
            Self::GetCpuFanRpm => 8,
            Self::GetGpuFanRpm => 9,
            Self::DisableModeEvent => 11,
            Self::EnableModeEvent => 12,
            Self::NotifyModeEvent => 13,
            Self::DisableCameraEvent => 14,
            Self::EnableCameraEvent => 15,
            Self::NotifyCameraEvent => 16,
            Self::DisableMicrophoneEvent => 17,
            Self::EnableMicrophoneEvent => 18,
            Self::NotifyMicrophoneEvent => 19,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoMethodPacket {
    command: u32,
    data: [u8; 8],
}

impl DoMethodPacket {
    pub const fn new(command: u32) -> Self {
        Self {
            command,
            data: [0; 8],
        }
    }

    pub const fn from_command(command: DoMethodCommand) -> Self {
        Self::new(command.code())
    }

    pub const fn with_data(mut self, data: [u8; 8]) -> Self {
        self.data = data;
        self
    }

    pub fn encode(&self) -> [u8; INPUT_LEN] {
        let mut out = [0; INPUT_LEN];
        out[..4].copy_from_slice(&MAGIC);
        out[4..8].copy_from_slice(&self.command.to_le_bytes());
        out[16..24].copy_from_slice(&self.data);
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemIoKind {
    Memory,
    Port,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemIoOperation {
    Read,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemIoPacket {
    address: u32,
    kind: MemIoKind,
    operation: MemIoOperation,
    width: u8,
    index: u8,
    data: u8,
}

impl MemIoPacket {
    pub const fn memory_read(address: u32, width: u8) -> Self {
        Self {
            address,
            kind: MemIoKind::Memory,
            operation: MemIoOperation::Read,
            width,
            index: 0,
            data: 0,
        }
    }

    pub const fn memory_write(address: u32, width: u8, data: u8) -> Self {
        Self {
            address,
            kind: MemIoKind::Memory,
            operation: MemIoOperation::Write,
            width,
            index: 0,
            data,
        }
    }

    pub const fn port_read(port: u16, index: u8) -> Self {
        Self {
            address: port as u32,
            kind: MemIoKind::Port,
            operation: MemIoOperation::Read,
            width: 8,
            index,
            data: 0,
        }
    }

    pub const fn port_write(port: u16, index: u8, data: u8) -> Self {
        Self {
            address: port as u32,
            kind: MemIoKind::Port,
            operation: MemIoOperation::Write,
            width: 8,
            index,
            data,
        }
    }

    pub fn encode(&self) -> [u8; INPUT_LEN] {
        let mut out = [0; INPUT_LEN];
        out[..4].copy_from_slice(&MAGIC);
        out[4..8].copy_from_slice(&self.address.to_le_bytes());
        out[12] = self.kind as u8;
        out[13] = self.operation as u8;
        out[14] = self.width;
        out[15] = self.index;
        out[16] = self.data;
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmiPacket {
    command: u32,
    write: bool,
    length: u8,
    data: u8,
}

impl SmiPacket {
    pub const fn read(command: u32) -> Self {
        Self {
            command,
            write: false,
            length: 0,
            data: 0,
        }
    }

    pub const fn write(command: u32, length: u8, data: u8) -> Self {
        Self {
            command,
            write: true,
            length,
            data,
        }
    }

    pub fn encode(&self) -> [u8; INPUT_LEN] {
        let mut out = [0; INPUT_LEN];
        out[..4].copy_from_slice(&MAGIC);
        out[4..8].copy_from_slice(&self.command.to_le_bytes());
        out[12] = self.write as u8;
        out[13] = self.length;
        out[16] = self.data;
        out
    }
}
