pragma solidity ^0.8.20;

contract Malformed {
    address owner;

    modifier onlyOwner( {
        require(msg.sender == owner);
        _
    }

    modifier {
        _;
    }

    modifier twice()() {
        _; _;
    }

    function a() external onlyOwner onlyOwner( {
    }

    function b() external returns (uint256) {
        return 1;
