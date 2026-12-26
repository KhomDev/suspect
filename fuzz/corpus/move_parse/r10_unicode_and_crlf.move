module fuzz::unicode_crlf {
	const MSG: vector<u8> = b"café казна 🔐";
	struct Vault has key { admin: address, total: u64 }
	// комментарий עם עברית
	public entry fun bump(v: &mut Vault) {
		v.total = v.total + 1;
	}
}
