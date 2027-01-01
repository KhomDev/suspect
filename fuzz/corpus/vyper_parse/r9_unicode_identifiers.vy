# pragma version >=0.4.0

café_owner: public(address)
баланс: public(HashMap[address, uint256])
label: public(String[32])

@deploy
def __init__():
    self.café_owner = msg.sender
    self.label = "cafe"

@external
def déposer():
    self.баланс[msg.sender] += 1
