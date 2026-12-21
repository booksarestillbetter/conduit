// web/src/hooks/useWindowedRows.ts
import { useCallback, useEffect, useLayoutEffect, useRef, useState, RefObject } from 'react';

/**
 * Renders only the rows in (and just around) the scrolled view of a long list or table. The
 * rest are stood in for by two spacers whose heights keep the scroll bar and position right.
 *
 * Rows may differ a little in height: the hook measures the rows it has rendered and uses
 * their average for the rows it hasn't.
 *
 * Usage: put `topPad`/`bottomPad` spacers before and after `items.slice(start, end)`, and
 * pass the scrolling element as `scrollRef`. `measureRef` goes on the element that directly
 * contains the rendered rows (a `<tbody>` or list).
 */
export function useWindowedRows<T extends HTMLElement>(
  count: number,
  scrollRef: RefObject<HTMLElement | null>,
  options: { estimate?: number; overscan?: number } = {},
) {
  const { estimate = 56, overscan = 12 } = options;
  const measureRef = useRef<T | null>(null);
  const [rowHeight, setRowHeight] = useState(estimate);
  const [range, setRange] = useState({ start: 0, end: Math.min(count, 60) });

  const recompute = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    // Where the rows begin inside the scroller (a table header, a toolbar above them...).
    const box = measureRef.current;
    const listTop = box ? box.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop : 0;
    const top = Math.max(0, el.scrollTop - listTop);
    const first = Math.floor(top / rowHeight);
    const visible = Math.ceil(el.clientHeight / rowHeight);
    const start = Math.max(0, first - overscan);
    const end = Math.min(count, first + visible + overscan);
    setRange((r) => (r.start === start && r.end === end ? r : { start, end }));
  }, [count, rowHeight, overscan, scrollRef]);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    let frame = 0;
    const onScroll = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(recompute);
    };
    el.addEventListener('scroll', onScroll, { passive: true });
    const ro = new ResizeObserver(onScroll);
    ro.observe(el);
    recompute();
    return () => {
      cancelAnimationFrame(frame);
      el.removeEventListener('scroll', onScroll);
      ro.disconnect();
    };
  }, [recompute, scrollRef]);

  // Learn the real row height from the rows that have been drawn. Every height measured so
  // far counts (by row position), not just the rows on screen now: averaging only the current
  // screen let the guess flip between a stretch of tall rows and a stretch of short ones, and
  // each flip moved the window onto the other stretch. That fed back on itself until React
  // stopped with "Maximum update depth exceeded" and the page went blank.
  const measured = useRef(new Map<number, number>());
  const pending = useRef(0);
  useLayoutEffect(() => {
    const box = measureRef.current;
    if (!box) return;
    const rows = Array.from(box.children).filter((c) => !(c as HTMLElement).dataset.spacer) as HTMLElement[];
    if (rows.length === 0) return;
    const first = Math.min(range.start, count);
    rows.forEach((r, i) => {
      const h = r.getBoundingClientRect().height;
      if (h > 0) measured.current.set(first + i, h);
    });
    let sum = 0;
    let n = 0;
    for (const [idx, h] of measured.current) {
      if (idx >= count) continue;
      sum += h;
      n += 1;
    }
    if (n === 0) return;
    const avg = sum / n;
    // Ignore small drift, and apply the change on the next frame rather than inside this
    // render, so a change can never chain into another synchronous update.
    if (Math.abs(avg - rowHeight) <= Math.max(2, rowHeight * 0.03)) return;
    cancelAnimationFrame(pending.current);
    pending.current = requestAnimationFrame(() => {
      const el = scrollRef.current;
      // Keep the rows you are looking at in place: everything above them moves by the change.
      if (el && first > 0) el.scrollTop += first * (avg - rowHeight);
      setRowHeight(avg);
    });
  });
  useEffect(() => () => cancelAnimationFrame(pending.current), []);
  // Positions shift when the list changes length (filters, new torrents): forget stale ones.
  useEffect(() => {
    for (const idx of measured.current.keys()) if (idx >= count) measured.current.delete(idx);
  }, [count]);

  const start = Math.min(range.start, count);
  const end = Math.min(Math.max(range.end, start), count);
  return {
    start,
    end,
    topPad: start * rowHeight,
    bottomPad: Math.max(0, (count - end) * rowHeight),
    measureRef,
    /** Scroll back to the first row (e.g. after the filter changes). */
    reset: () => {
      if (scrollRef.current) scrollRef.current.scrollTop = 0;
      setRange({ start: 0, end: Math.min(count, 60) });
    },
  };
}
