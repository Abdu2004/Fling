/**
 * Production replacement for `mock.ts`. Release bundles must never contain
 * demo devices, sample files or fabricated transfers.
 */
export class MockBridge {
  constructor() {
    throw new Error("The Fling simulator is development-only.");
  }
}
