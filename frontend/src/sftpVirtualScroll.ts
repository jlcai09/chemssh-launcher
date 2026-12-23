export const FILE_ROW_SLOT_HEIGHT = 40
export const VIRTUAL_ROW_OVERSCAN = 10

export interface RowMetrics {
  rowSlotHeight: number
  parentRowSlotHeight: number
}

export interface RowMetricsMeasurement {
  bodyClientHeight: number
  firstRowHeight: number
  firstRowMarginTop: number
  firstRowMarginBottom: number
  measuredRowStep: number
  hasParentRow: boolean
  parentHeight: number
  parentMarginTop: number
  parentMarginBottom: number
  hasOrdinaryRow: boolean
}

export interface VirtualRange {
  start: number
  end: number
}

export interface VirtualRangeInput {
  count: number
  rowSlotHeight: number
  parentSlotHeight: number
  scrollTop: number
  viewportHeight: number
  overscan?: number
}

export interface ScrollIntoViewInput {
  index: number
  rowSlotHeight: number
  parentSlotHeight: number
  scrollTop: number
  viewportHeight: number
}

function clamp(value: number, min: number, max: number) {
  if (max < min) return min
  return Math.min(Math.max(value, min), max)
}

export function effectiveRowSlotHeight(rowSlotHeight: number, fallback = FILE_ROW_SLOT_HEIGHT): number {
  return Number.isFinite(rowSlotHeight) && rowSlotHeight > 0 ? rowSlotHeight : fallback
}

export function computeRowMetricsUpdate(current: RowMetrics, measurement: RowMetricsMeasurement): RowMetrics {
  if (!Number.isFinite(measurement.bodyClientHeight) || measurement.bodyClientHeight <= 0) {
    return current
  }

  let rowSlotHeight = effectiveRowSlotHeight(current.rowSlotHeight)
  if (measurement.hasOrdinaryRow && Number.isFinite(measurement.firstRowHeight) && measurement.firstRowHeight > 0) {
    const rowGap = Math.max(measurement.firstRowMarginTop || 0, measurement.firstRowMarginBottom || 0)
    const computedSlot = measurement.measuredRowStep > 0
      ? measurement.measuredRowStep
      : measurement.firstRowHeight + rowGap
    if (Number.isFinite(computedSlot) && computedSlot > 0) {
      rowSlotHeight = computedSlot
    }
  }

  let parentRowSlotHeight = current.parentRowSlotHeight
  if (!measurement.hasParentRow) {
    parentRowSlotHeight = 0
  } else if (Number.isFinite(measurement.parentHeight) && measurement.parentHeight > 0) {
    const nextMarginTop = measurement.hasOrdinaryRow
      ? measurement.firstRowMarginTop || 0
      : measurement.parentMarginBottom || 0
    parentRowSlotHeight =
      (measurement.parentMarginTop || 0) +
      measurement.parentHeight +
      Math.max(measurement.parentMarginBottom || 0, nextMarginTop)
  }

  return { rowSlotHeight, parentRowSlotHeight }
}

export function computeVirtualRange(input: VirtualRangeInput): VirtualRange {
  if (input.count <= 0) return { start: 0, end: 0 }

  const slotHeight = effectiveRowSlotHeight(input.rowSlotHeight)
  const overscan = input.overscan ?? VIRTUAL_ROW_OVERSCAN
  const viewportHeight = Math.max(0, input.viewportHeight)
  const itemScrollTop = Math.max(0, input.scrollTop - input.parentSlotHeight)
  const visibleSlots = Math.max(1, Math.ceil(viewportHeight / slotHeight))
  const firstVisible = clamp(Math.floor(itemScrollTop / slotHeight), 0, Math.max(0, input.count - 1))
  const lastVisible = Math.min(input.count, firstVisible + visibleSlots)

  return {
    start: clamp(firstVisible - overscan, 0, input.count),
    end: clamp(lastVisible + overscan, 0, input.count)
  }
}

export function computeSpacerHeights(count: number, range: VirtualRange, rowSlotHeight: number) {
  const slotHeight = effectiveRowSlotHeight(rowSlotHeight)
  return {
    top: Math.max(0, range.start) * slotHeight,
    bottom: Math.max(0, count - range.end) * slotHeight
  }
}

export function computeScrollIntoViewTop(input: ScrollIntoViewInput): number | null {
  const slotHeight = effectiveRowSlotHeight(input.rowSlotHeight)
  const sticky = Math.max(0, input.parentSlotHeight)
  const rowTop = sticky + input.index * slotHeight
  const rowBottom = rowTop + slotHeight
  const visibleTop = input.scrollTop + sticky
  const visibleBottom = input.scrollTop + input.viewportHeight

  if (rowTop < visibleTop) {
    return Math.max(0, rowTop - sticky)
  }
  if (rowBottom > visibleBottom) {
    return rowBottom - input.viewportHeight
  }
  return null
}
