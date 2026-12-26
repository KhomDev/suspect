# pragma version >=0.4.0

event Deposited:
    account: indexed(address)
    amount: uint256

event Withdrawn:
    account: indexed(address)
    amount: uint256

event FeeRecipientSet:
    recipient: indexed(address)

owner: public(address)
fee_recipient: public(address)
fee_bps: public(uint256)
balances: public(HashMap[address, uint256])

@deploy
def __init__():
    self.owner = msg.sender
    self.fee_recipient = msg.sender

@external
@payable
def deposit():
    self.balances[msg.sender] += msg.value
    log Deposited(account=msg.sender, amount=msg.value)

@external
def set_fee_recipient(recipient: address):
    assert msg.sender == self.owner, "not owner"
    assert recipient != empty(address), "zero recipient"
    self.fee_recipient = recipient
    log FeeRecipientSet(recipient=recipient)

@external
def sweep(to: address):
    assert msg.sender == self.owner, "not owner"
    assert to != empty(address), "zero recipient"
    send(to, self.balance)

@external
@nonreentrant
def withdraw(amount: uint256):
    assert self.balances[msg.sender] >= amount, "insufficient balance"
    self.balances[msg.sender] -= amount
    raw_call(msg.sender, b"", value=amount)
    log Withdrawn(account=msg.sender, amount=amount)

@external
def set_fee_bps(bps: uint256):
    assert msg.sender == self.owner, "not owner"
    assert bps <= 1_000, "fee too high"
    self.fee_bps = bps
