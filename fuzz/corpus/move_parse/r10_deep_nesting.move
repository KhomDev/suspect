module fuzz::deep {
    struct Box<T> has drop { inner: T }
    struct Holder has key { id: u64, nested: Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<Box<u64>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>> }

    public entry fun nested_fn(a: address, b: address, mut x: u64) {
        assert!(((((((((((((((((((((((((((((((((((((((((a == b)))))))))))))))))))))))))))))))))))))))), 1);
        { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { x = x + 1; } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } }
    }
}
