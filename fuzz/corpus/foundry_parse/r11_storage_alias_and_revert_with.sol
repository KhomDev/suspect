contract Aliases {
    mapping(address => mapping(address => uint256)) public allowance;
    function tf(address from, address token, address to, uint256 amt) external {
        uint256 storage allowed = allowance[from][msg.sender];
        if (allowed < amt) NotAuthorized.selector.revertWith();
        allowed -= amt;
        IERC20(token).transferFrom(from, to, amt);
    }
    function truncated(address a) external {
        address x = a;
        if (x == address(0)) Bad.selector.revertWith(
