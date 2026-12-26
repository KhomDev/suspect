# pragma version >=0.4.0

owner: public(address)

@
def no_name():
    pass

@external(
def unclosed():
    pass

@@external
def doubled():
    pass

@external @view
def same_line() -> address:
    return self.owner

@nonreentrant("lock"
@external
def bad_lock():
    self.owner = msg.sender

@external
def missing_colon()
    pass
