import type { Measure } from "../../types/artifacts.js";

const symbols: Record<string, string> = { EUR: "€", USD: "$", GBP: "£" };
export function amount(m: Measure, n = m.value) {
  const symbol = symbols[m.unit];
  const value = String(Math.abs(n));
  const sign = n < 0 ? "−" : "";
  if (typeof symbol === "string") {
    return sign + symbol + value;
  }
  return sign + value + (m.unit === "count" ? "" : m.unit === "%" ? "%" : " " + m.unit);
}

// The reader subtracts two observations. A move from 60% to 72% is
// 12 percentage points, even though the relative change is 20%.
export function difference(m: Measure, delta: number) {
  const points = Math.abs(delta) === 1 ? "percentage point" : "percentage points";
  const unit = m.unit === "%" || m.unit === "percent" ? points : m.unit;
  return (delta > 0 ? "+" : "") + amount({ ...m, unit }, delta);
}
