pragma solidity ^0.8.20;

// contract Fake { function delegatecall() external { selfdestruct(payable(msg.sender)); } }
/* require(msg.sender == owner);
   modifier onlyOwner() { _; }
   /* nested-looking */ 
contract Comments {
    string public note = "require(msg.sender == owner) // delegatecall selfdestruct";
    string public braces = "} } { contract }";
    bytes public raw = hex"7b7d";
    address public owner;

    function describe() external pure returns (string memory) {
        return "onlyOwner modifier assert revert \" escaped";
    }

    function touch() external {
        // owner = msg.sender;
        owner = owner;
    }
}
