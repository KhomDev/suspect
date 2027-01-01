@external
def calls(tok: address, to: address):
    bal: uint256 = staticcall IERC20(tok).balanceOf(
    raw_call(tok, b"", is_static_call=True
    extcall IERC20(tok).transfer(to, 1
    raw_call(tok, b"")
