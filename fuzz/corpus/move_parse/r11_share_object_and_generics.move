module demo::shared {
    public struct Pool has key { id: UID }
    public struct Params has store { v: u64 }
    public entry fun create<Params: store + drop, T: key>(p: Params, ctx: &mut TxContext) {
        let pool = Pool { id: object::new(ctx) };
        transfer::share_object(pool);
        transfer::public_share_object(pool);
    }
}
module demo::other {
    public struct Params has store { v: u64 }
    public fun touch(p: &mut Params) { p.v = 1; }
}
