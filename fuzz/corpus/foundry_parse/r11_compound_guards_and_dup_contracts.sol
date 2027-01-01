contract ERC20 {
    address public deployer;
    uint256 public deadline;
    function deploy(address payable to) external {
        if (msg.sender != deployer && block.timestamp <= deadline && (1 == 1 || 2 == 2)) revert();
        to.transfer(1);
    }
}
contract ERC20 {
    uint256 public total;
    function mint() external { total += 1; }
}
