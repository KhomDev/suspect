# pragma version >=0.4.0

owner: public(address)
balances: public(HashMap[address, uint256])

@external
def withdraw(amount: uint256):
    assert self.balances[msg.sender] >= amount, "insufficient
    raw_call(msg.sender, b"", value=am