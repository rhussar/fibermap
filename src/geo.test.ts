import { describe, expect, it } from 'vitest'
import { fmtMiles, metersPerPixel, unionBounds } from './geo'

describe('geo helpers', () => {
  it('unions layer bounds', () => {
    expect(unionBounds([
      { id: 1, name: 'a', source: '', visible: true, features: 1, bounds: [-97, 32, -96, 33] },
      { id: 2, name: 'b', source: '', visible: true, features: 1, bounds: [-98, 31, -97.5, 32.5] },
      { id: 3, name: 'c', source: '', visible: true, features: 0, bounds: null },
    ])).toEqual([-98, 31, -96, 33])
    expect(unionBounds([])).toBeNull()
  })
  it('computes meters per pixel at the equator', () => {
    expect(metersPerPixel(0, 0)).toBeCloseTo(78271.5, 0)
  })
  it('formats miles', () => {
    expect(fmtMiles(1234.56)).toBe('1,235')
    expect(fmtMiles(12.34)).toBe('12.3')
  })
})
