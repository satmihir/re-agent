`rescale(150.0, (0.0, 100.0), (0.0, 1.0))` returns 1.5, but the doc comment says the result is clamped to the target range, so it should be 1.0. Please fix rescale so it does what its doc says.
