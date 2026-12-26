module demo::caps {
    public struct AdminCap has key { id: UID }
    public struct Vault has key { id: UID, owner: address }
    public struct Fixed has copy, drop { raw: u128 }
    public fun read_val(x: Fixed, y: &Vault, z: &mut Vault): u128 { x.raw }
    public entry fun op1(_cap: &AdminCap, v: &mut Vault) { v.owner = @0x1; }
    public entry fun op2(_admin_cap: &AdminCap, v: &mut Vault) { v.owner = @0x2; }
    public entry fun malformed(a: &mut &mut Vault<T, ) { }
}
