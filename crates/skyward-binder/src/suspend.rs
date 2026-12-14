//! Android's system suspend AIDL v1. The NXP Weaver transport requests a
//! wake lock even for getConfig, before it talks to the secure element.

use crate::parcel::{Parcel, Reader};
use crate::serve::{Object, Objects};
use crate::status::{self, Refusal};
use std::sync::{Arc, Weak};

pub const SERVICE: &str = "android.system.suspend.ISystemSuspend/default";
const SUSPEND: &str = "android.system.suspend.ISystemSuspend";
const LOCK: &str = "android.system.suspend.IWakeLock";
const HASH: &str = "082a58c2505b703702f34ab8abcb1d1b5e890be4";
const ACQUIRE: u32 = 1;
const RELEASE: u32 = 1;

struct Suspend<C>(Weak<Objects<C>>);
struct WakeLock(skyward_sys::wake::Lock);

impl<C: 'static> Object<C> for Suspend<C> {
    fn interface(&self) -> &'static str {
        SUSPEND
    }

    fn version(&self) -> i32 {
        1
    }

    fn hash(&self) -> &'static str {
        HASH
    }

    fn call(&self, _: &C, code: u32, read: &mut Reader) -> Result<Option<Parcel>, Refusal> {
        if code != ACQUIRE {
            return Ok(None);
        }
        // Both PARTIAL and FULL prevent CPU suspend. The display remains
        // under the UI's control. Never log a caller-supplied lock name.
        if !matches!(read.i32(), Ok(0 | 1)) || read.string().is_err() {
            return Err(Refusal::illegal_argument("invalid wake lock request"));
        }
        let objects = self.0.upgrade().ok_or_else(|| Refusal::illegal_state("suspend service stopped"))?;
        let id = objects.lend(Arc::new(WakeLock(skyward_sys::wake::Lock::acquire())));
        let mut reply = status::went_through();
        reply.object(id);
        Ok(Some(reply))
    }
}

impl<C> Object<C> for WakeLock {
    fn interface(&self) -> &'static str {
        LOCK
    }

    fn version(&self) -> i32 {
        1
    }

    fn hash(&self) -> &'static str {
        HASH
    }

    fn call(&self, _: &C, code: u32, _: &mut Reader) -> Result<Option<Parcel>, Refusal> {
        if code != RELEASE {
            return Ok(None);
        }
        self.0.release();
        Ok(Some(status::went_through()))
    }

    fn let_go(&self, _: &C) {
        self.0.release();
    }
}

#[cfg(target_os = "android")]
pub fn register(binder: &crate::driver::Binder, objects: &Arc<Objects<crate::driver::Binder>>) -> anyhow::Result<()> {
    use anyhow::Context;
    if crate::service::find(binder, SERVICE)?.is_some() {
        return Ok(());
    }
    let number = objects.keep(Arc::new(Suspend(Arc::downgrade(objects))));
    crate::service::add(binder, SERVICE, number).context("register SystemSuspend for Weaver")?;
    // Check through a separate client before Weaver can wait for a
    // missing service indefinitely. This does not attempt a credential.
    let client = crate::driver::Binder::open()?;
    let handle = crate::service::find(&client, SERVICE)?.context("SystemSuspend unavailable after registration")?;
    anyhow::ensure!(crate::service::interface(&handle)? == SUSPEND, "unexpected SystemSuspend interface");
    let _ = skyward_sys::kmsg("SystemSuspend ready for Weaver wake locks");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parcel::Payload;
    use crate::serve::Answer;

    #[test]
    fn acquire_release_and_client_death() {
        let objects = Arc::new(Objects::<()>::default());
        let service = objects.keep(Arc::new(Suspend(Arc::downgrade(&objects))));
        let acquire = |kind| {
            let mut call = Parcel::call(SUSPEND);
            call.i32(kind);
            call.string("OMAPI");
            let Answer::Reply(reply) = objects.answer(&(), service, ACQUIRE, call.bytes()) else { panic!() };
            reply
        };
        let invalid = acquire(2);
        assert!(status::ok(&mut Reader::new(invalid.bytes())).is_err());
        assert!(!skyward_sys::wake::held());
        for kind in [0, 1] {
            let reply = acquire(kind);
            status::ok(&mut Reader::new(reply.bytes())).unwrap();
            assert_eq!(reply.addresses(), &[4]);
            let id = u64::from_le_bytes(reply.bytes()[12..20].try_into().unwrap());
            assert!(objects.serves(id));
            assert!(skyward_sys::wake::held());
            if kind == 0 {
                for _ in 0..2 {
                    let call = Parcel::call(LOCK);
                    assert!(matches!(objects.answer(&(), id, RELEASE, call.bytes()), Answer::Reply(_)));
                    assert!(!skyward_sys::wake::held());
                }
            }
            objects.let_go(&(), id);
            assert!(!objects.serves(id));
            assert!(!skyward_sys::wake::held());
        }
    }
}
