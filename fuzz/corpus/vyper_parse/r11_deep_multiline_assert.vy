vault: public(address)

@external
def check_deep(a: address, b: address):
    assert (
        a not in [
            empty(address),
            self,
            self.vault,
            b,
        ]
        and (
            b != empty(address)
            or "(" == "]"
        )
    ), "deep check failed"
    self.vault = a
