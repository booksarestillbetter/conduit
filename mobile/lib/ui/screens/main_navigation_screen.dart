import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:shared_preferences/shared_preferences.dart';
import '../../core/constants/app_colors.dart';
import '../../providers/telemetry_provider.dart';
import '../../providers/torrents_provider.dart';
import '../../providers/nodes_provider.dart';
import '../layout/adaptive.dart';
import '../widgets/side_nav.dart';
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

  static const String _sidebarKey = 'sidebar_open';
  bool _sidebarOpen = true;

  static const List<NavDestination> _destinations = [
    NavDestination(Icons.monitor_heart_outlined, Icons.monitor_heart, 'Health'),
    NavDestination(Icons.search, Icons.search, 'Search'),
    NavDestination(Icons.swap_vert, Icons.swap_vert_circle, 'Torrents'),
    NavDestination(Icons.pets_outlined, Icons.pets, 'Pipeline'),
    NavDestination(Icons.settings_outlined, Icons.settings, 'Settings'),
  ];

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
    SharedPreferences.getInstance().then((p) {
      if (mounted) setState(() => _sidebarOpen = p.getBool(_sidebarKey) ?? true);
    });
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
    telemetry.chartVisible = _currentIndex == 0;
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

  void _select(int index) {
    setState(() => _currentIndex = index);
    _syncPolling();
  }

  void _openFetcher(String node) {
    final torrents = context.read<TorrentsProvider>();
    // A second tap shows every fetcher again.
    torrents.setSelectedNode(_currentIndex == _torrentsTab && torrents.selectedNode == node ? 'all' : node);
    _select(_torrentsTab);
  }

  void _toggleSidebar() {
    setState(() => _sidebarOpen = !_sidebarOpen);
    SharedPreferences.getInstance().then((p) => p.setBool(_sidebarKey, _sidebarOpen));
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
    final width = MediaQuery.sizeOf(context).width;
    final sidebar = width >= Breakpoints.sidebar;
    final canOpen = width >= Breakpoints.sidebarOpen;
    return Scaffold(
      body: Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (sidebar)
          SideNav(
            destinations: _destinations,
            selected: _currentIndex,
            onSelect: _select,
            onOpenFetcher: _openFetcher,
            open: canOpen && _sidebarOpen,
            onToggle: canOpen ? _toggleSidebar : null,
          ),
        // Keyed, so turning the device keeps every page as it was.
        Expanded(
          key: const ValueKey('pages'),
          child: MediaQuery.removePadding(
            context: context,
            removeLeft: sidebar,
            child: IndexedStack(
              index: _currentIndex,
              children: [
                // Off for hidden pages: stops their animations, and the open torrent's refresh.
                for (final (i, screen) in _screens.indexed) TickerMode(enabled: i == _currentIndex, child: screen),
              ],
            ),
          ),
        ),
      ]),
      bottomNavigationBar: sidebar
          ? null
          : Container(
              decoration: const BoxDecoration(border: Border(top: BorderSide(color: ConduitColors.border))),
              child: BottomNavigationBar(
                type: BottomNavigationBarType.fixed,
                currentIndex: _currentIndex,
                onTap: _select,
                items: [
                  for (final d in _destinations)
                    BottomNavigationBarItem(icon: Icon(d.icon), activeIcon: Icon(d.activeIcon), label: d.label),
                ],
              ),
            ),
    );
  }
}
