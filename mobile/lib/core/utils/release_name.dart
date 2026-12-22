/// Reading a release name the way the web app's picker does, so both suggest the same title.
library;

final _ext = RegExp(r'\.(mkv|mp4|avi|m4v|ts|wmv)$', caseSensitive: false);
final _split = RegExp(r'[._\s-]+');
final _stop = RegExp(r'^((19|20)\d{2}|s\d{1,2}(e\d+)*|\d{3,4}[pi]|uhd|web|bluray|hdtv)$', caseSensitive: false);

/// The title part of a release name: `Paws.2024.1080p.WEB` → `Paws`.
String searchFrom(String name) {
  final words = name.replaceAll(_ext, '').split(_split).where((w) => w.isNotEmpty).toList();
  var end = -1;
  for (var i = 1; i < words.length; i++) {
    if (_stop.hasMatch(words[i].replaceAll(RegExp(r'[()\[\]]'), ''))) {
      end = i;
      break;
    }
  }
  return (end > 0 ? words.sublist(0, end) : words.take(4).toList()).join(' ');
}

String _plain(String s) => s
    .toLowerCase()
    .replaceAll(RegExp(r"['’]"), '')
    .replaceAll('&', ' and ')
    .replaceAll(RegExp(r'[^\p{L}\p{N}]+', unicode: true), ' ')
    .trim();

/// The year a release name gives, if any. A year at the very start is part of the title.
int? yearOf(String name) {
  if (name.length < 2) return null;
  final m = RegExp(r'(?:^|[^\d])((?:19|20)\d{2})(?!\d)').firstMatch(name.substring(1));
  return m == null ? null : int.tryParse(m.group(1)!);
}

/// The one a release name clearly means: the same title, and the same year when the name has one.
T? bestMatch<T>(List<T> items, String name, String Function(T) title, int? Function(T) year) {
  final want = _plain(searchFrom(name));
  final y = yearOf(name);
  final same = items.where((i) => _plain(title(i).replaceAll(RegExp(r'\s*\(\d{4}\)$'), '')) == want).toList();
  if (y != null) {
    for (final i in same) {
      if (year(i) == y) return i;
    }
    return null;
  }
  return same.length == 1 ? same.first : null;
}

/// `Show.S02E03E04` → season `2`.
String seasonOf(String name) => RegExp(r'\bS(\d{1,2})', caseSensitive: false).firstMatch(name)?.group(1) ?? '';

/// `Show.S02E03E04` → `3, 4`.
String episodesOf(String name) {
  final m = RegExp(r'\bS\d{1,2}((?:[ .]?E\d{1,3})+)', caseSensitive: false).firstMatch(name);
  if (m == null) return '';
  return RegExp(r'\d+').allMatches(m.group(1)!).map((e) => int.parse(e.group(0)!)).join(', ');
}
