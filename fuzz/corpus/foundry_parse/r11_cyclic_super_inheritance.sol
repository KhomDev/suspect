contract A is B {
    mapping(address => uint256) public bal;
    function transferFrom(address src, address dst, uint256 amt) public virtual override {
        super.transferFrom(src, dst, amt);
        IERC20(dst).transfer(src, amt);
    }
}
contract B is A {
    function transferFrom(address src, address dst, uint256 amt) public virtual override {
        super.transferFrom(src, dst, amt);
    }
}
