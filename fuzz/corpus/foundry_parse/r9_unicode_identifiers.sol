pragma solidity ^0.8.20;

contract Unicode {
    string public constant LABEL = unicode"café казна 🔐";
    string public greeting = "éè owner onlyOwner";
    mapping(address => uint256) public soldes;

    function déposer() external payable {
        soldes[msg.sender] += msg.value;
    }
}
