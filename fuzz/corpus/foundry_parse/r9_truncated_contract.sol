pragma solidity ^0.8.20;

contract Half {
    modifier onlyOwner() {
        require(msg.sender == ow