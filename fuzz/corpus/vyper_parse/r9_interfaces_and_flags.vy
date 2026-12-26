# pragma version >=0.4.0

interface Token:
    def transfer(to: address, amount: uint256) -> bool: nonpayable
    def balanceOf(owner: address) -> uint256: view

event Swept:
    token: indexed(address)
    amount: uint256

owner: public(address)
token: public(Token)

@deploy
def __init__(token: address):
    self.owner = msg.sender
    self.token = Token(token)

@external
def sweep(to: address):
    amount: uint256 = staticcall self.token.balanceOf(self)
    assert extcall self.token.transfer(to, amount)
    log Swept(token=self.token.address, amount=amount)

@external
def forward(target: address, data: Bytes[128]):
    raw_call(target, data, is_delegate_call=True)
