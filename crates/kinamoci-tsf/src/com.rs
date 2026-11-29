//! DLL の入り口(COM のエクスポート)と、クラスファクトリー。
//!
//! アプリは、`DllGetClassObject` でクラスファクトリーをもらい、そこからテキストサービス(`TextService`)を作る。
//! `regsvr32` は、`DllRegisterServer` / `DllUnregisterServer` を呼ぶ。
//!
//! **パニックを、アプリに漏らさない**: Rust のパニックが、COM のメソッドの外(アプリ側)に出ると、アプリごと落ちる。
//! そのため、アプリから呼ばれる入り口は、すべて [`guarded`] か `catch_unwind` で包む。

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, HMODULE, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

use crate::guids::CLSID_KINAMOCI;
use crate::log::log;
use crate::registration;
use crate::text_service::TextService;

/// COM のメソッドの呼び出し(`windows` クレートでは `unsafe`)を書く。
macro_rules! call {
    ($e:expr) => {
        // SAFETY: `windows` クレートの COM のメソッドは、有効なインターフェースと有効な引数を渡せば安全に呼べる。
        // ここでは、Rust 側で生きているインターフェースの参照と、呼び出しの間だけ有効な値(スタックやヒープの値)しか渡さない
        unsafe { $e }
    };
}
pub(crate) use call;

/// 作った COM のオブジェクトの数 + LockServer の数。0 のときだけ、DLL を解放してよい。
pub(crate) static OBJECT_COUNT: AtomicU32 = AtomicU32::new(0);

/// この DLL のモジュールハンドル(`DllMain` で覚える。登録のときに、DLL のパスを調べるのに使う)。
static MODULE: AtomicUsize = AtomicUsize::new(0);

/// この DLL のモジュールハンドル。
pub(crate) fn module() -> HMODULE {
    HMODULE(MODULE.load(Ordering::Relaxed) as *mut c_void)
}

/// COM のメソッドの中身を、パニックしても外に出さないように包む。パニックは、ログに書いて `E_FAIL` にする。
pub(crate) fn guarded<T>(what: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result,
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            log!("panic in {what}: {message}");
            Err(E_FAIL.into())
        }
    }
}

const DLL_PROCESS_ATTACH: u32 = 1;

/// DLL が読み込まれたときに呼ばれる。ここでは、モジュールハンドルを覚えるだけ(ローダーロックの中なので、ほかは何もしない)。
#[unsafe(no_mangle)]
pub extern "system" fn DllMain(module: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(module.0 as usize, Ordering::Relaxed);
    }
    BOOL::from(true)
}

/// アプリが、クラスのファクトリーを求める。
///
/// # Safety
/// `rclsid` と `riid` は有効な GUID を指し、`ppv` は書き込める領域を指すこと(COM の約束)。
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    std::panic::catch_unwind(|| {
        if rclsid.is_null() || riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }
        // SAFETY: 3つのポインターは、null でないことを確かめた。有効な領域であることは、呼び出し側の約束
        let clsid = unsafe {
            *ppv = std::ptr::null_mut();
            *rclsid
        };
        if clsid != CLSID_KINAMOCI {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = ClassFactory.into();
        // SAFETY: `riid` と `ppv` は有効なポインター(上で確かめた)。`query` は、対応するインターフェースを `ppv` に書く
        unsafe { factory.query(riid, ppv) }
    })
    .unwrap_or(E_FAIL)
}

/// DLL を解放してよいか(作ったオブジェクトが、1つも残っていないか)。
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECT_COUNT.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

/// `regsvr32` が呼ぶ。COM のクラスと、TSF のプロファイルを登録する。
#[unsafe(no_mangle)]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    std::panic::catch_unwind(|| match registration::register_server() {
        Ok(()) => S_OK,
        Err(e) => {
            log!("DllRegisterServer failed: {e}");
            e.code()
        }
    })
    .unwrap_or(E_FAIL)
}

/// `regsvr32 /u` が呼ぶ。登録を消す。途中まで登録された状態でも、消せるものは消す。
#[unsafe(no_mangle)]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    std::panic::catch_unwind(|| match registration::unregister_server() {
        Ok(()) => S_OK,
        Err(e) => {
            log!("DllUnregisterServer failed: {e}");
            e.code()
        }
    })
    .unwrap_or(E_FAIL)
}

#[implement(IClassFactory)]
struct ClassFactory;

impl IClassFactory_Impl for ClassFactory_Impl {
    fn CreateInstance(
        &self,
        punkouter: Ref<IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> Result<()> {
        guarded("CreateInstance", || {
            if ppvobject.is_null() || riid.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: `ppvobject` は null でない(上で確かめた)。呼び出し側が有効な領域を渡す約束になっている
            call!(*ppvobject = std::ptr::null_mut());
            if punkouter.as_ref().is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let service: IUnknown = TextService::new().into();
            // SAFETY: `riid` と `ppvobject` は有効なポインター(上で確かめた)
            unsafe { service.query(riid, ppvobject).ok() }
        })
    }

    fn LockServer(&self, flock: BOOL) -> Result<()> {
        if flock.as_bool() {
            OBJECT_COUNT.fetch_add(1, Ordering::SeqCst);
        } else {
            OBJECT_COUNT.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::TextServices::ITfTextInputProcessorEx;

    /// COM のオブジェクトを作る流れを、登録なしで確かめる(1つのテストにまとめて、順番に動かす。
    /// オブジェクトの数を数える `OBJECT_COUNT` は、プロセスで共有するため)。
    #[test]
    fn class_factory_creates_the_text_service() {
        // 知らないクラス ID は断る
        let mut ppv = std::ptr::null_mut();
        let other = GUID::from_u128(1);
        // SAFETY: すべて有効なポインター
        let hr = unsafe { DllGetClassObject(&other, &IClassFactory::IID, &mut ppv) };
        assert_eq!(hr, CLASS_E_CLASSNOTAVAILABLE);
        assert!(ppv.is_null());

        // 自分のクラス ID なら、ファクトリーを返す
        // SAFETY: すべて有効なポインター
        let hr = unsafe { DllGetClassObject(&CLSID_KINAMOCI, &IClassFactory::IID, &mut ppv) };
        assert_eq!(hr, S_OK);
        assert!(!ppv.is_null());
        // SAFETY: `DllGetClassObject` が、IClassFactory のポインターを返した(上で確かめた)。所有権はここに移る
        let factory = unsafe { IClassFactory::from_raw(ppv) };

        {
            // SAFETY: 有効なファクトリーに対する呼び出し
            let tip: ITfTextInputProcessorEx = unsafe { factory.CreateInstance(None) }.unwrap();
            assert_eq!(DllCanUnloadNow(), S_FALSE);
            // 起動(Activate)していなくても、止める(Deactivate)のは安全でなければならない
            // SAFETY: 有効なテキストサービスに対する呼び出し
            unsafe { tip.Deactivate() }.unwrap();
        }
        drop(factory);
        // 作ったオブジェクトを全部手放したら、DLL を解放してよい
        assert_eq!(DllCanUnloadNow(), S_OK);
    }
}
