# pragma version >=0.4.0

owner: public(address)

@external
def broken():
	self.owner = msg.sender
