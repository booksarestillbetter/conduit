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

  // Learn the real row height from what's on screen (skipping the two spacers).
  useLayoutEffect(() => {
    const box = measureRef.current;
    if (!box) return;
    const rows = Array.from(box.children).filter((c) => !(c as HTMLElement).dataset.spacer) as HTMLElement[];
    if (rows.length === 0) return;
    const avg = rows.reduce((sum, r) => sum + r.getBoundingClientRect().height, 0) / rows.length;
    if (avg > 0 && Math.abs(avg - rowHeight) > 1) setRowHeight(avg);
  });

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
