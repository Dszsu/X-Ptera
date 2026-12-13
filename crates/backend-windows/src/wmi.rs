use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use windows::core::{w, BSTR, PCWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayCreateVector, SafeArrayUnaccessData,
};
use windows::Win32::System::Variant::*;
use windows::Win32::System::Wmi::*;

pub const FAIL: u32 = 0x8000_0001;

pub fn init_thread() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

pub fn init_security() {
    unsafe {
        let _ = CoInitializeSecurity(
            None,
            -1,
            None,
            None,
            RPC_C_AUTHN_LEVEL_DEFAULT,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
            None,
        );
    }
}

fn connect(namespace: &str) -> windows::core::Result<IWbemServices> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let service = locator.ConnectServer(
            &BSTR::from(namespace),
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None,
        )?;
        CoSetProxyBlanket(
            &service,
            10,
            0,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )?;
        Ok(service)
    }
}

fn next(enumerator: &IEnumWbemClassObject) -> Option<IWbemClassObject> {
    let mut objects = [None];
    let mut returned = 0u32;
    unsafe {
        let _ = enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned);
    }
    if returned == 1 {
        objects[0].take()
    } else {
        None
    }
}

fn fail() -> windows::core::Error {
    windows::core::Error::from_hresult(windows::core::HRESULT(0x8000_4005u32 as i32))
}

fn variant_string(value: &VARIANT) -> Option<String> {
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        (inner.vt == VT_BSTR).then(|| inner.Anonymous.bstrVal.to_string())
    }
}

fn variant_u32(value: &VARIANT) -> Option<u32> {
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        match inner.vt {
            VT_I4 | VT_INT => Some(inner.Anonymous.lVal as u32),
            VT_UI4 | VT_UINT => Some(inner.Anonymous.ulVal),
            VT_I2 => Some(inner.Anonymous.iVal as u32),
            VT_UI2 => Some(inner.Anonymous.uiVal as u32),
            VT_I1 => Some(inner.Anonymous.cVal as u32),
            VT_UI1 => Some(inner.Anonymous.bVal as u32),
            _ => None,
        }
    }
}

fn get_property(object: &IWbemClassObject, name: PCWSTR) -> Option<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { object.Get(name, 0, &mut value, None, None).ok()? };
    Some(value)
}

fn byte_array_variant(data: &[u8]) -> windows::core::Result<VARIANT> {
    unsafe {
        let array = SafeArrayCreateVector(VT_UI1, 0, data.len() as u32);
        if array.is_null() {
            return Err(fail());
        }
        let mut pointer = std::ptr::null_mut();
        SafeArrayAccessData(array, &mut pointer)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), pointer.cast::<u8>(), data.len());
        SafeArrayUnaccessData(array)?;
        let mut value = VARIANT::default();
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = VARENUM(VT_ARRAY.0 | VT_UI1.0);
        inner.Anonymous.parray = array;
        Ok(value)
    }
}

pub struct AcpiMethod {
    service: IWbemServices,
    class: IWbemClassObject,
    path: BSTR,
    method_cache: HashMap<String, (BSTR, IWbemClassObject)>,
}

// All calls are serialized by WindowsBackend's mutex. WMI proxies are usable
// from the process's multithreaded apartment after CoInitializeEx.
unsafe impl Send for AcpiMethod {}
unsafe impl Sync for AcpiMethod {}

impl AcpiMethod {
    pub fn open() -> windows::core::Result<Self> {
        init_thread();
        init_security();
        let service = connect("root\\wmi")?;
        unsafe {
            let enumerator = service.CreateInstanceEnum(
                &BSTR::from("ACPIMethod"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )?;
            let instance = next(&enumerator).ok_or_else(fail)?;
            let path = BSTR::from(
                get_property(&instance, w!("__PATH"))
                    .and_then(|value| variant_string(&value))
                    .unwrap_or_default(),
            );
            let mut class = None;
            service.GetObject(
                &BSTR::from("ACPIMethod"),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                Some(&mut class),
                None,
            )?;
            let class = class.unwrap();
            let mut method_cache = HashMap::new();
            for name in ["DoMethod", "MemIO", "IOPort", "SMI", "GetFantable", "SetFantable"] {
                let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
                let mut sig = None;
                if class
                    .GetMethod(PCWSTR(wide.as_ptr()), 0, &mut sig, std::ptr::null_mut())
                    .is_ok()
                {
                    if let Some(sig_obj) = sig {
                        if let Ok(input_inst) = sig_obj.SpawnInstance(0) {
                            method_cache.insert(name.to_string(), (BSTR::from(name), input_inst));
                        }
                    }
                }
            }
            Ok(Self {
                service,
                class,
                path,
                method_cache,
            })
        }
    }

    pub fn call(&self, method: &str, data: &[u8]) -> u32 {
        self.try_call(method, data).unwrap_or(FAIL)
    }

    fn try_call(&self, method: &str, data: &[u8]) -> windows::core::Result<u32> {
        unsafe {
            let mut value = byte_array_variant(data)?;
            let exec_res = if let Some((bstr_name, input)) = self.method_cache.get(method) {
                let put_res = input.Put(w!("IData"), 0, &value, 0);
                let _ = VariantClear(&mut value);
                put_res?;
                let mut output = None;
                self.service.ExecMethod(
                    &self.path,
                    bstr_name,
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None,
                    input,
                    Some(&mut output),
                    None,
                )?;
                output
            } else {
                let method_name: Vec<u16> = method.encode_utf16().chain([0]).collect();
                let mut input_signature = None;
                self.class.GetMethod(
                    PCWSTR(method_name.as_ptr()),
                    0,
                    &mut input_signature,
                    std::ptr::null_mut(),
                )?;
                let input_signature = input_signature.ok_or_else(fail)?;
                let input = input_signature.SpawnInstance(0)?;
                let put_res = input.Put(w!("IData"), 0, &value, 0);
                let _ = VariantClear(&mut value);
                put_res?;
                let mut output = None;
                self.service.ExecMethod(
                    &self.path,
                    &BSTR::from(method),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None,
                    &input,
                    Some(&mut output),
                    None,
                )?;
                output
            };
            let output = exec_res.ok_or_else(fail)?;
            let value = get_property(&output, w!("OData")).ok_or_else(fail)?;
            variant_u32(&value).ok_or_else(fail)
        }
    }
}

/// Zero-CPU background WMI event listener for `Acpi_ModeEvent`
/// (fires immediately when the user presses the physical performance-mode key on the laptop).
pub struct ModeEventWatcher {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl ModeEventWatcher {
    pub fn start<F>(callback: F) -> Self
    where
        F: Fn(u32) + Send + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let join = thread::Builder::new()
            .name("xptera-mode-wmi".into())
            .spawn(move || {
                init_thread();
                init_security();
                let Ok(service) = connect("root\\wmi") else {
                    return;
                };
                let enumerator = unsafe {
                    service.ExecNotificationQuery(
                        &BSTR::from("WQL"),
                        &BSTR::from("SELECT * FROM Acpi_ModeEvent"),
                        WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                        None,
                    )
                };
                let Ok(enumerator) = enumerator else {
                    return;
                };
                while !stop_flag.load(Ordering::Relaxed) {
                    let mut objects = [None];
                    let mut returned = 0u32;
                    let hr = unsafe { enumerator.Next(200, &mut objects, &mut returned) };
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    if hr.is_ok() && returned == 1 {
                        if let Some(obj) = objects[0].take() {
                            let pmode = if let Some(mut val) = get_property(&obj, w!("PMode")) {
                                let parsed = variant_u32(&val).unwrap_or(0);
                                unsafe {
                                    let _ = VariantClear(&mut val);
                                }
                                parsed
                            } else {
                                0
                            };
                            callback(pmode);
                        }
                    }
                }
            })
            .ok();
        Self { stop, join }
    }
}

impl Drop for ModeEventWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}
