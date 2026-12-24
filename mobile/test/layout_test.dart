import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:conduit_mobile/providers/app_lock_provider.dart';
import 'package:conduit_mobile/providers/auth_provider.dart';
import 'package:conduit_mobile/providers/nodes_provider.dart';
import 'package:conduit_mobile/providers/telemetry_provider.dart';
import 'package:conduit_mobile/providers/torrents_provider.dart';
import 'package:conduit_mobile/ui/screens/main_navigation_screen.dart';
import 'package:conduit_mobile/ui/widgets/side_nav.dart';
import 'package:conduit_mobile/ui/widgets/torrent_card.dart';

void main() {
  testWidgets('the layout follows the width, and turning the device keeps the page', (t) async {
    SharedPreferences.setMockInitialValues({});
    FlutterSecureStorage.setMockInitialValues({});
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    final torrents = TorrentsProvider();
    Future<void> resize(double w, double h) async {
      t.view.physicalSize = Size(w, h);
      await t.pump();
      await t.pump(const Duration(milliseconds: 300));
    }

    await resize(412, 915);
    await t.pumpWidget(MultiProvider(
      providers: [
        ChangeNotifierProvider(create: (_) => AppLockProvider()),
        ChangeNotifierProvider(create: (_) => AuthProvider()),
        ChangeNotifierProvider(create: (_) => TelemetryProvider()),
        ChangeNotifierProvider.value(value: torrents),
        ChangeNotifierProvider(create: (_) => NodesProvider()),
      ],
      child: const MaterialApp(home: MainNavigationScreen()),
    ));
    await t.pump();
    expect(find.byType(BottomNavigationBar), findsOneWidget);
    expect(find.byType(SideNav), findsNothing);

    await t.tap(find.text('Torrents').last);
    await t.pump();
    torrents.applyFull([
      {'compound_id': 'a:1', 'name': 'Good.Boy', 'node': 'a', 'status': 'seeding'},
    ]);
    await resize(800, 1280);
    expect(find.byType(BottomNavigationBar), findsNothing);
    expect(find.byType(SideNav), findsOneWidget);
    expect(find.byType(TorrentCard).hitTestable(), findsOneWidget, reason: 'still on Torrents');
    expect(find.text('Pick a torrent to see its details'), findsNothing);

    await resize(1280, 800);
    expect(find.text('Pick a torrent to see its details'), findsOneWidget);
    final wide = t.getSize(find.byType(SideNav)).width;
    await t.tap(find.byTooltip('Make the sidebar smaller'));
    await t.pump();
    expect(t.getSize(find.byType(SideNav)).width, lessThan(wide));

    await t.tap(find.byType(TorrentCard));
    await t.pump();
    expect(find.byTooltip('Close'), findsOneWidget);
    expect(find.byType(TorrentCard).hitTestable(), findsOneWidget, reason: 'the list stays beside the details');

    await t.pumpWidget(const SizedBox());
    await t.pump(const Duration(minutes: 1));
  });
}
