abstract contract Base {
    address private _owner;
    modifier onlyOwner() { _checkOwner(); _; }
    function _checkOwner() internal view { if (_msgSender() != _owner) revert(); }
    modifier cyclicA() { _cB(); _; }
    function _cB() internal { _cA(); }
    function _cA() internal { _cB(); }
}
contract Child is Base {
    function act(address payable to) external onlyOwner cyclicA {
        to.transfer(1);
    }
}
