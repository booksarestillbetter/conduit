import 'package:material_ui/material_ui.dart';
import '../../core/constants/app_colors.dart';

/// Where the layout changes, by the width there is to use rather than by kind of device, so a
/// tablet in split screen gets the phone layout and a phone on its side gets the wider one.
abstract final class Breakpoints {
  /// From here a sidebar replaces the bottom bar.
  static const double sidebar = 600;

  /// From here the sidebar has room for labels, speeds and the fetchers.
  static const double sidebarOpen = 1000;

  /// From here a page can show two things side by side.
  static const double twoPane = 760;
}

/// Keeps text and forms at a readable width in the middle of a wide screen.
class ReadableWidth extends StatelessWidget {
  final double maxWidth;
  final Widget child;
  const ReadableWidth({super.key, this.maxWidth = 760, required this.child});

  @override
  Widget build(BuildContext context) =>
      Align(alignment: Alignment.topCenter, child: ConstrainedBox(constraints: BoxConstraints(maxWidth: maxWidth), child: child));
}

/// A list with the picked item's details beside it. Both are always there on a wide screen, so
/// the list doesn't rearrange itself under your finger when you pick something.
class ListDetail extends StatelessWidget {
  final Widget list;

  /// Null shows [hint] in its place.
  final Widget? detail;
  final String hint;

  /// Set when there's room for both.
  final bool split;
  const ListDetail({super.key, required this.list, required this.detail, required this.hint, required this.split});

  @override
  Widget build(BuildContext context) => Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Expanded(flex: 5, child: list),
        if (split) const VerticalDivider(width: 1),
        if (split)
          Expanded(
            flex: 6,
            child: detail ??
                ColoredBox(
                  color: ConduitColors.background,
                  child: Center(
                    child: Column(mainAxisSize: MainAxisSize.min, children: [
                      const Icon(Icons.touch_app_outlined, size: 40, color: ConduitColors.textDark),
                      const SizedBox(height: 12),
                      Text(hint, style: const TextStyle(color: ConduitColors.textMuted, fontSize: 13)),
                    ]),
                  ),
                ),
          ),
      ]);
}

/// A number that counts to its new value instead of jumping.
class AnimatedNumber extends StatelessWidget {
  final int value;
  final String Function(int) format;
  final TextStyle? style;
  const AnimatedNumber(this.value, {super.key, this.format = _plain, this.style});

  static String _plain(int v) => '$v';

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
        tween: Tween(end: value.toDouble()),
        duration: MediaQuery.disableAnimationsOf(context) ? Duration.zero : const Duration(milliseconds: 600),
        curve: Curves.easeOutCubic,
        builder: (_, v, _) => Text(format(v.round()), style: style, maxLines: 1),
      );
}
