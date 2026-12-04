#[path="../core/src/generated_identity.rs"]mod generated_identity;
#[path="../core/src/platform/identity.rs"]mod identity;

fn properties(key:&[u8],out:&mut[u8;256])->bool {
    let value=match key {
        b"ro.build.version\0"=>generated_identity::FIRMWARE_VERSION,
        b"ro.build.customer_version\0"=>generated_identity::FIRMWARE_BUILD,
        _=>return false,
    };
    out[..value.len()].copy_from_slice(value);true
}

#[test]
fn absent_model_uses_registered_device_only_after_exact_runtime_match() {
    let mut output=[0;256];
    assert!(identity::read_model(properties,&mut output));
    assert_eq!(&output[..generated_identity::DEVICE_NAME.len()],generated_identity::DEVICE_NAME);
    for wrong in [0,1,2] {
        let read:fn(&[u8],&mut[u8;256])->bool=match wrong {
            0=>|_,_|false,
            1=>|key,out|{let ok=properties(key,out);if key==b"ro.build.version\0" {out[0]=b'9';}ok},
            _=>|key,out|{let ok=properties(key,out);if key==b"ro.build.customer_version\0" {out[0]=b'X';}ok},
        };
        assert!(!identity::read_model(read,&mut output));
        assert_eq!(output,[0;256]);
    }
    assert!(identity::read_model(|key,out| {
        if key!=b"ro.product.model\0" {panic!("valid runtime model must be preserved");}
        out[..8].copy_from_slice(b"Ceramic\0");true
    },&mut output));
    assert_eq!(&output[..8],b"Ceramic\0");
}

#[test]
fn boot_identity_requires_every_byte_including_terminators_without_firmware_calls() {
    use generated_identity::*;
    let read=|address:usize| {
        if address>=BOOT_BUILD_ADDRESS {
            FIRMWARE_BUILD[address-BOOT_BUILD_ADDRESS]
        } else { FIRMWARE_VERSION[address-BOOT_VERSION_ADDRESS] }
    };
    assert!(identity::matches_boot_identity(read));
    for (address,bytes) in [(BOOT_VERSION_ADDRESS,FIRMWARE_VERSION),(BOOT_BUILD_ADDRESS,FIRMWARE_BUILD)] {
        for offset in 0..bytes.len() {
            assert!(!identity::matches_boot_identity(|at| read(at) ^ if at==address+offset {1} else {0}));
        }
    }
}
