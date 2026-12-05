#![allow(dead_code)]
//! Host validation of the actual bounded home registration implementation.
mod cube_abi {
    #[derive(Clone,Copy)]
    pub struct Resident {pub resource_sampler:bool,pub data:usize,pub length:usize,pub callback:usize}
    impl Resident {
        pub fn contains_data(self,p:usize,n:usize)->bool {p>=self.data && p<=self.data+self.length && n<=self.data+self.length-p}
        pub fn contains_callback(self,p:usize)->bool {p==self.callback}
    }
}
mod cube_runtime {
    use std::sync::atomic::{AtomicBool,Ordering};
    static OWNER:AtomicBool=AtomicBool::new(true);
    pub fn is_ui_owner()->bool {OWNER.load(Ordering::Relaxed)}
    pub fn owner(value:bool) {OWNER.store(value,Ordering::Relaxed);}
}
mod homepage {pub unsafe fn changed() {}}
mod components {pub fn backend()->chaos_ui::Backend {panic!("not used in registration validation")}}
mod ui {pub fn overlay_backend()->chaos_ui::OverlayBackend {panic!("not used in registration validation")}}
mod io {pub unsafe fn chaos_fs_read(_p:*const u8,_b:*mut u8,_n:u32)->i32 {-5}}
mod cube_readouts {
include!("../core/src/cube_readouts.rs");

#[cfg(test)]
mod tests {
    use super::*;
    unsafe extern "C" fn refresh(_:u32,_:chaos_sdk::cube::ReadResource,_:*mut HomeCardValue)->i32 {0}
    unsafe extern "C" fn foreign(_:u32,_:chaos_sdk::cube::ReadResource,_:*mut HomeCardValue)->i32 {0}
    fn count()->usize {unsafe {(*ptr::addr_of!(CARDS)).iter().flatten().count()}}
    #[test]
    fn registration_is_copied_bounded_owned_and_transactional() {unsafe {
        let mut cards=[HomeCard {size:mem::size_of::<HomeCard>() as u32,key:0,title:[0;64],progress:1,refresh:Some(refresh)};MAX_HOME_CARDS];
        for (i,card) in cards.iter_mut().enumerate() {card.key=i as u32;card.title[..5].copy_from_slice(b"Home\0");}
        let resident=Resident {resource_sampler:true,data:cards.as_ptr() as usize,length:mem::size_of_val(&cards),callback:refresh as *const () as usize};
        let register=||register_cards(7,cards.as_ptr(),cards.len() as u32);
        assert_eq!(register(),-13); // no activation window
        assert_eq!(activate(0,7,resident,|| {
            crate::cube_runtime::owner(false);assert_eq!(register(),-13);crate::cube_runtime::owner(true);
            assert_eq!(register_cards(8,cards.as_ptr(),1),-22);
            assert_eq!(register_cards(7,ptr::null(),1),-22);
            assert_eq!(register_cards(7,cards.as_ptr(),0),-22);
            assert_eq!(register_cards(7,cards.as_ptr(),9),-22);
            assert_eq!(register_cards(7,4 as *const HomeCard,1),-22);
            assert_eq!(register(),0);assert_eq!(register(),-17);-5
        }),-5);
        assert_eq!(count(),0); // failed activate publishes nothing
        for invalid in 0..5 {
            let saved=cards[0];
            match invalid {0=>cards[0].title=[b'a';64],1=>cards[0].progress=2,
                2=>cards[0].size=0,3=>cards[0].refresh=Some(foreign),_=>cards[0].key=cards[1].key};
            assert_eq!(activate(0,7,resident,||register_cards(7,cards.as_ptr(),8)),-22);
            assert_eq!(count(),0);cards[0]=saved;
        }
        for owner in 0..4 {assert_eq!(activate(owner,7,resident,||register_cards(7,cards.as_ptr(),8)),0);}
        assert_eq!(count(),32);
        assert_eq!(activate(4,7,resident,||register_cards(7,cards.as_ptr(),8)),-28);
        assert_eq!(count(),32);remove(99);assert_eq!(count(),32);
        cards[0].title[0]=b'X';
        assert_eq!((*ptr::addr_of!(CARDS))[0].unwrap().spec.title[0],b'H');
        remove(0);assert_eq!(count(),24);
        for owner in 1..4 {remove(owner);}
        assert_eq!(count(),0);
    }}
}

}
