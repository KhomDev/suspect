pragma solidity ^0.8.20;

contract Nested {
    uint256 public depth;

    function deep(uint256 x) external {
        unchecked {
            if (x > 0) {
                for (uint256 i = 0; i < x; i++) {
                    while (i < 3) {
                        if (i == 1) {
                            {
                                {
                                    {
                                        depth += i;
                                    }
                                }
                            }
                        }
                        i++;
                    }
                }
            } else {
                depth = 0;
            }
        }
    }
}
