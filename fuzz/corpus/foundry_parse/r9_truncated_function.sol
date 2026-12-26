pragma solidity ^0.8.20;

contract Truncated {
    address public owner;
    mapping(address => uint256) public balances;

    function withdraw(uint256 amount) external {
        require(balances[msg.sender] >= amount, "insufficient
        (bool ok,) = msg.sender.call{value: amount}(""