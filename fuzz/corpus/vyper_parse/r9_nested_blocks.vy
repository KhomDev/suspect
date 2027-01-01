# pragma version >=0.4.0

total: public(uint256)

@external
def deep(n: uint256) -> uint256:
    acc: uint256 = 0
    for i: uint256 in range(8):
        if i > n:
            for j: uint256 in range(4):
                if j == 2:
                    if i % 2 == 0:
                        acc += i * j
                    else:
                        acc += j
                else:
                    acc += 1
        else:
            acc += n
    self.total = acc
    return acc
