// SPDX-License-Identifier: AGPL-3.0-only

// The shading language's own functions, for numbers of the type T, whose
// names begin as N makes them. lanes.h includes this twice: for one number,
// and for four.
//
// They are as near as the eye can tell and no nearer, and have no branches,
// which a small processor pays for.

// C(x) is a constant, as it is quickest to have it. N(whole_one), added to a
// number and taken away again, leaves the nearest whole one (for numbers
// below about four million), and the last bits of the sum are that whole
// number's own.
#define C(x) N(const)(x)

INLINE T N(min)(T a, T b) { return N(least)(a, b); }
INLINE T N(max)(T a, T b) { return N(greatest)(a, b); }
// Between nothing and one.
INLINE T N(part)(T x) { return N(least)(N(greatest)(N(all)(0.0f), x), N(all)(1.0f)); }

INLINE T N(floor)(T x) {
  const B i = N(whole)(x);
  // Less one where it was rounded up, a yes being minus one.
  return N(number)(i + N(less)(x, N(number)(i)));
}
INLINE T N(ceil)(T x) { return -N(floor)(-x); }
INLINE T N(abs)(T x) { return N(of_bits)(N(bits)(x) & 0x7fffffff); }
INLINE T N(sign)(T x) { return N(one)(N(less)(N(all)(0.0f), x)) - N(one)(N(less)(x, N(all)(0.0f))); }
INLINE T N(step)(T edge, T x) { return N(one)(~N(less)(x, edge)); }

// With the sign of what it is divided by, whose inverse is known.
INLINE T N(mod_by)(T x, T m, T inverse) {
  const T r = x - m * N(floor)(x * inverse);
  // One over a number is not quite that, and a multiple may come out whole.
  return N(pick)(N(less)(r, m), r, r - m);
}
INLINE T N(mod)(T x, T m) { return N(mod_by)(x, m, N(over)(m)); }

INLINE T N(smoothstep)(T low, T high, T x) {
  const T t = N(part)((x - low) * N(over)(high - low));
  return t * t * (3.0f - 2.0f * t);
}

// Within a quarter turn either way. This and the rest are off by less than
// one part in ten thousand.
INLINE T N(sine_near)(T r) {
  const T r2 = r * r;
  return r * (C(0.999696776f) + r2 * (r2 * C(0.00751437834f) - C(0.165673083f)));
}
// Half turns are taken off in two parts, the first short enough to be exact,
// and every other one is upside down.
INLINE T N(sin)(T x) {
  const T sum = x * C(0.318309886f) + N(whole_one);
  const T n = sum - N(whole_one);
  return N(of_bits)(N(bits)(N(sine_near)((x - n * C(3.140625f)) - n * C(0.0009676536f))) ^ (N(bits)(sum) << 31));
}
INLINE T N(cos)(T x) {
  const T sum = x * C(0.318309886f) - 0.5f + N(whole_one);
  const T n = sum - N(whole_one) + 0.5f;
  return N(of_bits)(N(bits)(N(sine_near)((x - n * C(3.140625f)) - n * C(0.0009676536f))) ^ (~N(bits)(sum) << 31));
}
INLINE T N(tan)(T x) { return N(sin)(x) * N(over)(N(cos)(x)); }

INLINE T N(atan2)(T y, T x) {
  const T ax = N(abs)(x), ay = N(abs)(y);
  const B steep = N(less)(ax, ay);
  const T a = N(least)(ax, ay) * N(over)(N(greatest)(N(greatest)(ax, ay), C(1e-30f)));
  const T a2 = a * a;
  T r = a * (C(0.999213813f) + a2 * (a2 * (C(0.146264463f) - a2 * C(0.0389865132f)) - C(0.321174969f)));
  r = N(pick)(steep, C(1.57079633f) - r, r);
  r = N(pick)(N(less)(x, N(all)(0.0f)), C(3.14159265f) - r, r);
  return N(of_bits)(N(bits)(r) ^ (N(bits)(y) & (int)0x80000000));
}
INLINE T N(atan)(T x) { return N(atan2)(x, N(all)(1.0f)); }
INLINE T N(asin)(T x) { return N(atan2)(x, N(sqrt)(1.0f - x * x)); }
INLINE T N(acos)(T x) { return N(atan2)(N(sqrt)(1.0f - x * x), x); }

// Two to a power, for the two after it.
INLINE T N(exp2_near)(T x) {
  x = N(least)(N(greatest)(x, C(-126.0f)), C(127.0f));
  const T sum = x + N(whole_one);
  const B n = N(bits)(sum) - N(bits)(N(whole_one));
  const T f = x - (sum - N(whole_one));
  return N(of_bits)(N(bits)(C(0.999928074f) + f * (C(0.693260986f) + f * (C(0.242611122f) + f * C(0.055171668f)))) + (n << 23));
}
// The same, but exact for a whole number: a picture may take a number's
// digits apart with these.
INLINE T N(exp2)(T x) {
  x = N(least)(N(greatest)(x, C(-126.0f)), C(127.0f));
  const T sum = x + N(whole_one);
  const B n = N(bits)(sum) - N(bits)(N(whole_one));
  const T f = x - (sum - N(whole_one));
  return N(of_bits)(N(bits)(N(all)(1.0f) + f * (C(0.693124211f) + f * (C(0.240240996f) + f * (C(0.0559062804f) + f * C(0.00958274265f))))) + (n << 23));
}
INLINE T N(exp)(T x) { return N(exp2_near)(x * C(1.44269504f)); }
// Of a number above nothing.
INLINE T N(log2)(T x) {
  // The part is taken about one, from 0.71 to 1.41, where the series is short.
  const B e = (N(bits)(x) - 0x3f3504f3) >> 23;
  const T m = N(of_bits)(N(bits)(x) - (e << 23));
  const T t = (m - 1.0f) * N(over)(m + 1.0f);
  const T t2 = t * t;
  return N(number)(e) + t * (C(2.88522847f) + t2 * C(0.9835415f));
}
INLINE T N(log)(T x) { return N(log2)(x) * C(0.693147181f); }
// Nothing to a power is nothing, and so is less than nothing, which has no
// answer: some pictures come a hair below it.
INLINE T N(pow)(T x, T e) { return N(pick)(N(less)(N(all)(0.0f), x), N(exp2_near)(e * N(log2)(x)), N(all)(0.0f)); }

#undef C
