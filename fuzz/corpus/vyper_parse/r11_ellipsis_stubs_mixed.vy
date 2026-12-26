@external
def stub_inline(a: address): ...

@external
def stub_block(a: address):
    ...  # interface stub

@external
def stub_pass_ellipsis(a: address):
    ...

@external
def real_fn(a: address):
    assert msg.sender == a
