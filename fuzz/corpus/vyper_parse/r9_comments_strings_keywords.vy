# pragma version >=0.4.0
# @external def fake(): raw_call(msg.sender, b"") assert msg.sender == self.owner
# @nonreentrant

note: public(String[96])
owner: public(address)

@external
def set_note():
    self.note = "assert msg.sender == self.owner # @nonreentrant raw_call selfdestruct"
    triple: String[64] = """@external
def hidden():
    send(self.owner, self.balance)"""
    self.note = triple

@external
@view
def owner_is_caller() -> bool:
    return msg.sender == self.owner  # assert inside a comment: assert False
