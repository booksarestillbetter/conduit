// ignore_for_file: invalid_use_of_visible_for_testing_member
// Takes the README's mobile pictures: the real app, running against the demo (demo/run.sh).
// On a Mac, in mobile/:  flutter test --update-goldens tool/screenshots_test.dart
import 'dart:convert';
import 'dart:io';
import 'package:conduit_mobile/core/storage/session_manager.dart';
import 'package:conduit_mobile/main.dart';
import 'package:conduit_mobile/ui/widgets/torrent_card.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:shared_preferences/shared_preferences.dart';

const _demo = 'http://127.0.0.1:4343';
const _phone = Size(412, 915);
const _tablet = Size(1280, 800);

Future<void> _fonts() async {
  final flutter = Platform.environment['FLUTTER_ROOT']!;
  final material = '$flutter/bin/cache/artifacts/material_fonts';
  Future<void> load(String family, List<String> files) async {
    final loader = FontLoader(family);
    for (final f in files.where((f) => File(f).existsSync())) {
      loader.addFont(File(f).readAsBytes().then((b) => ByteData.view(b.buffer)));
    }
    await loader.load();
  }

  await load('Roboto', [for (final w in ['Regular', 'Medium', 'Bold', 'Black']) '$material/Roboto-$w.ttf']);
  await load('MaterialIcons', ['$material/MaterialIcons-Regular.otf']);
  await load('monospace', ['/System/Library/Fonts/SFNSMono.ttf']);
  await load('Apple Symbols', ['/System/Library/Fonts/Apple Symbols.ttf']);
  await load('Apple Color Emoji', ['/System/Library/Fonts/Apple Color Emoji.ttc']);
}

/// Text without a font family gets the test framework's block font, and emoji have no fallback.
/// A phone picks both by itself; here they're filled in just before a picture is taken.
void _realFonts(RenderObject o) {
  if (o is RenderParagraph) {
    InlineSpan fix(InlineSpan s, [String family = 'Roboto']) => s is! TextSpan
        ? s
        : TextSpan(
            text: s.text,
            children: s.children?.map((c) => fix(c, s.style?.fontFamily ?? family)).toList(),
            style: (s.style ?? const TextStyle()).copyWith(
              fontFamily: s.style?.fontFamily ?? family,
              fontFamilyFallback: const ['Roboto', 'Apple Symbols', 'Apple Color Emoji'],
            ),
          );
    o.text = fix(o.text);
  }
  o.visitChildren(_realFonts);
}

void main() => testWidgets('README pictures', (t) async {
      HttpOverrides.global = null;
      SharedPreferences.setMockInitialValues({});
      FlutterSecureStorage.setMockInitialValues({});
      debugDisableShadows = false;
      t.view.devicePixelRatio = 2;
      addTearDown(t.view.reset);
      void size(Size s) => t.view.physicalSize = s * 2;
      Future<void> settle(int n) async {
        for (var i = 0; i < n; i++) {
          await t.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 300)));
          await t.pump(const Duration(milliseconds: 300));
        }
      }

      Future<void> shot(String name) async {
        _realFonts(t.renderObject(find.byType(MaterialApp)));
        await t.pump();
        await expectLater(find.byType(MaterialApp), matchesGoldenFile('../../docs/screenshots/$name.png'));
      }

      await t.runAsync(() async {
        await _fonts();
        final q = await HttpClient().postUrl(Uri.parse('$_demo/api/auth/login'));
        q.headers.contentType = ContentType.json;
        q.write(jsonEncode({'username': 'demo', 'password': 'conduit-demo-password'}));
        final b = jsonDecode(await utf8.decodeStream(await q.close()));
        await SessionManager.saveSession(serverUrl: _demo, token: b['token'], username: 'demo');
        await SessionManager.setSetupCompleted(true);
      });
      size(_phone);
      await t.pumpWidget(const ConduitApp());
      await settle(10);
      await shot('mobile-health');

      await t.tap(find.text('Search').last);
      await settle(2);
      await t.enterText(find.byType(TextField).first, 'wrath');
      await settle(8);
      await t.tap(find.text('Add').first);
      await settle(6);
      await shot('mobile-add');
      await t.tapAt(const Offset(200, 20));
      await settle(3);

      size(_tablet);
      await settle(2);
      await t.tap(find.text('Torrents').first);
      await settle(6);
      await t.tap(find.widgetWithText(TorrentCard, 'Woof Street').first);
      await settle(8);
      await shot('mobile-tablet');

      await t.pumpWidget(const SizedBox());
      await t.pump(const Duration(minutes: 1));
      debugDisableShadows = true;
    });
