import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import '../../core/constants/app_colors.dart';
import '../../providers/telemetry_provider.dart';
import '../../providers/torrents_provider.dart';
import '../../providers/nodes_provider.dart';
import 'dashboard_screen.dart';
import 'health_screen.dart';
import 'pipeline_screen.dart';
import 'search_screen.dart';
import 'settings_screen.dart';

class MainNavigationScreen extends StatefulWidget {
  const MainNavigationScreen({super.key});

  @override
  State<MainNavigationScreen> createState() => _MainNavigationScreenState();
}

class _MainNavigationScreenState extends State<MainNavigationScreen> with WidgetsBindingObserver {
  static const int _torrentsTab = 2;
  int _currentIndex = 0;
  bool _inForeground = true;

  late final List<Widget> _screens = [
    HealthScreen(onOpenTorrents: _openTorrents),
    const SearchScreen(),
    const DashboardScreen(),
    const PipelineScreen(),
    const SettingsScreen(),
  ];

  TelemetryProvider? _telemetry;
  TorrentsProvider? _torrents;
  NodesProvider? _nodes;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _telemetry = context.read<TelemetryProvider>();
      _torrents = context.read<TorrentsProvider>();
      _nodes = context.read<NodesProvider>();
      _syncPolling();
    });
  }

  /// Poll only what's needed: health while the app is open, the full torrent list (large on a
  /// big install) only while its tab is showing, nothing in the background.
  void _syncPolling() {
    final telemetry = _telemetry, torrents = _torrents, nodes = _nodes;
    if (telemetry == null || torrents == null || nodes == null) return;
    if (!_inForeground) {
      telemetry.stopListening(notify: false);
      torrents.stopPolling();
      nodes.stopRefreshing();
      return;
    }
    if (!telemetry.isPolling) telemetry.startListening();
    if (!nodes.isRefreshing) nodes.startRefreshing();
    if (_currentIndex == _torrentsTab) {
      if (!torrents.isPolling) torrents.startPolling();
    } else {
      torrents.stopPolling();
    }
  }

  void _openTorrents(String status) {
    context.read<TorrentsProvider>().setSelectedStatus(status);
    setState(() => _currentIndex = _torrentsTab);
    _syncPolling();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final foreground = state == AppLifecycleState.resumed;
    if (foreground == _inForeground) return;
    _inForeground = foreground;
    _syncPolling();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    // Signing out replaces this screen: stop the timers with it, so nothing keeps calling the
    // server without a session.
    _telemetry?.stopListening(notify: false);
    _torrents?.stopPolling();
    _nodes?.stopRefreshing();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: IndexedStack(index: _currentIndex, children: _screens),
      bottomNavigationBar: Container(
        decoration: const BoxDecoration(border: Border(top: BorderSide(color: ConduitColors.border))),
        child: BottomNavigationBar(
          type: BottomNavigationBarType.fixed,
          currentIndex: _currentIndex,
          onTap: (index) {
            setState(() => _currentIndex = index);
            _syncPolling();
          },
          items: const [
            BottomNavigationBarItem(icon: Icon(Icons.monitor_heart_outlined), activeIcon: Icon(Icons.monitor_heart), label: 'Health'),
            BottomNavigationBarItem(icon: Icon(Icons.search), activeIcon: Icon(Icons.search), label: 'Search'),
            BottomNavigationBarItem(icon: Icon(Icons.swap_vert), activeIcon: Icon(Icons.swap_vert_circle), label: 'Torrents'),
            BottomNavigationBarItem(icon: Icon(Icons.pets_outlined), activeIcon: Icon(Icons.pets), label: 'Pipeline'),
            BottomNavigationBarItem(icon: Icon(Icons.settings_outlined), activeIcon: Icon(Icons.settings), label: 'Settings'),
          ],
        ),
      ),
    );
  }
}
