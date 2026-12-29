The "large" network of NeuralFoil 0.3.3 by Peter Sharpe (MIT, see LICENSE), from its PyPI package. It was trained on
results of XFOIL.

`neuralfoil-large.bin` holds little-endian 32-bit floats: for each of the five layers its weights, row by row, then its
biases; after that the middle and the inverse spread of what it was trained on. Of the last layer only the first six
rows are kept: how sure it is, lift, drag, moment, and where the flow turns turbulent on each side.
