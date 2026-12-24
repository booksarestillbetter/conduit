import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import '../../core/constants/app_colors.dart';
import '../../core/models/torrent.dart';
import '../../core/models/zone.dart';
import '../../providers/telemetry_provider.dart';
import '../../providers/torrents_provider.dart';
import '../../providers/nodes_provider.dart';
import '../layout/adaptive.dart';
import '../widgets/torrent_card.dart';
import '../widgets/turtle_mode_button.dart';
import 'torrent_detail_screen.dart';
import '../widgets/notice_bell.dart';

class DashboardScreen extends StatefulWidget {
  const DashboardScreen({super.key});

  @override
  State<DashboardScreen> createState() => _DashboardScreenState();
}

class _DashboardScreenState extends State<DashboardScreen> {
  final _searchController = TextEditingController();

  /// The torrent whose details are open beside the list, and whether there's room for that.
  String? _openId;
  bool _wide = false;

  @override
  void dispose() {
    _searchController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final telemetry = context.watch<TelemetryProvider>();
    final torrentsProv = context.watch<TorrentsProvider>();
    final nodesProv = context.watch<NodesProvider>();

    final counts = telemetry.overview?.counts;
    final filtered = torrentsProv.filteredTorrents;
    final nodes = nodesProv.nodes;
    final zones = nodesProv.zones;
    final activeZone = nodesProv.activeZone;

    return LayoutBuilder(builder: (context, box) {
    _wide = box.maxWidth >= Breakpoints.twoPane;
    final open = _wide ? _openId : null;
    final count = (torrentsProv.isLoading && torrentsProv.rawTorrents.isEmpty) ? 0 : filtered.length;
    return ListDetail(
    split: _wide,
    hint: 'Pick a torrent to see its details',
    detail: open == null
        ? null
        : TorrentDetailScreen(key: ValueKey(open), compoundId: open, onClose: () => setState(() => _openId = null)),
    list: Scaffold(
      appBar: AppBar(
        title: const Text('Torrents', style: TextStyle(fontWeight: FontWeight.w800)),
        actions: [
          const NoticeBell(),
          if (zones.isNotEmpty)
            PopupMenuButton<String?>(
              initialValue: activeZone,
              tooltip: 'Filter by Zone',
              icon: Container(
                padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 4),
                decoration: BoxDecoration(
                  color: ConduitColors.surface,
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(color: ConduitColors.border),
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    const Icon(Icons.layers_outlined, size: 14, color: ConduitColors.brandLight),
                    const SizedBox(width: 4),
                    Text(
                      activeZone == null
                          ? 'All'
                          : (zones.firstWhere((z) => z.id == activeZone, orElse: () => ZoneConfig(id: '', name: activeZone)).name),
                      style: const TextStyle(fontSize: 11, color: ConduitColors.textPrimary),
                    ),
                  ],
                ),
              ),
              onSelected: (zid) => nodesProv.setActiveZone(zid),
              itemBuilder: (ctx) => [
                const PopupMenuItem(value: null, child: Text('All Zones (Global)')),
                ...zones.map((z) => PopupMenuItem(value: z.id, child: Text(z.name))),
              ],
            ),
          const TurtleModeButton(),
          const SizedBox(width: 8),
        ],
      ),
      body: RefreshIndicator(
        color: ConduitColors.brandLight,
        backgroundColor: ConduitColors.surface,
        onRefresh: () async {
          await Future.wait([
            torrentsProv.fetchTorrents(),
            nodesProv.fetchAll(),
            telemetry.refresh(),
          ]);
        },
        child: CustomScrollView(
          slivers: [
            SliverToBoxAdapter(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
            const SizedBox(height: 8),

            // Node Selector & Search Bar
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: Row(
                children: [
                  // Node Dropdown
                  Expanded(
                    flex: 4,
                    child: Container(
                      padding: const EdgeInsets.symmetric(horizontal: 10),
                      decoration: BoxDecoration(
                        color: ConduitColors.surface,
                        borderRadius: BorderRadius.circular(12),
                        border: Border.all(color: ConduitColors.border),
                      ),
                      child: DropdownButtonHideUnderline(
                        child: DropdownButton<String>(
                          value: torrentsProv.selectedNode,
                          isExpanded: true,
                          dropdownColor: ConduitColors.surface,
                          icon: const Icon(Icons.keyboard_arrow_down, size: 18, color: ConduitColors.textMuted),
                          items: [
                            const DropdownMenuItem(value: 'all', child: Text('All Nodes', style: TextStyle(fontSize: 12))),
                            ...nodes.map((n) => DropdownMenuItem(
                                  value: n.name,
                                  child: Text(n.name, style: const TextStyle(fontSize: 12), overflow: TextOverflow.ellipsis),
                                )),
                          ],
                          onChanged: (val) {
                            if (val != null) torrentsProv.setSelectedNode(val);
                          },
                        ),
                      ),
                    ),
                  ),
                  const SizedBox(width: 10),
                  // Search Input
                  Expanded(
                    flex: 6,
                    child: TextField(
                      controller: _searchController,
                      style: const TextStyle(fontSize: 12),
                      decoration: InputDecoration(
                        hintText: 'Search swarms...',
                        prefixIcon: const Icon(Icons.search, size: 16, color: ConduitColors.textMuted),
                        suffixIcon: _searchController.text.isNotEmpty
                            ? IconButton(
                                icon: const Icon(Icons.clear, size: 14, color: ConduitColors.textMuted),
                                onPressed: () {
                                  _searchController.clear();
                                  torrentsProv.setSearchQuery('');
                                },
                              )
                            : null,
                        contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
                      ),
                      onChanged: (val) => torrentsProv.setSearchQuery(val),
                    ),
                  ),
                ],
              ),
            ),

            const SizedBox(height: 10),

            // Status Filter Chips
            SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: Row(
                children: [
                  _buildFilterChip('All (${counts?.total ?? 0})', 'all', torrentsProv),
                  _buildFilterChip('Downloading (${counts?.downloading ?? 0})', 'downloading', torrentsProv),
                  _buildFilterChip('Seeding (${counts?.seeding ?? 0})', 'seeding', torrentsProv),
                  _buildFilterChip('Active (${counts?.active ?? 0})', 'active', torrentsProv),
                  _buildFilterChip('Idle (${counts?.idle ?? 0})', 'idle', torrentsProv),
                  _buildFilterChip('Queued (${counts?.queued ?? 0})', 'queued', torrentsProv),
                  _buildFilterChip('Checking (${counts?.checking ?? 0})', 'checking', torrentsProv),
                  _buildFilterChip('Paused (${counts?.paused ?? 0})', 'paused', torrentsProv),
                  _buildFilterChip('Circuit broken', 'circuit_broken', torrentsProv),
                  _buildFilterChip('Errors (${counts?.errors ?? 0})', 'error', torrentsProv),
                ],
              ),
            ),

            const SizedBox(height: 8),

            // Torrents List
            if (torrentsProv.isLoading && torrentsProv.rawTorrents.isEmpty)
              const Padding(
                padding: EdgeInsets.all(40),
                child: Center(child: CircularProgressIndicator(color: ConduitColors.brandLight)),
              )
            else if (filtered.isEmpty)
              Padding(
                padding: const EdgeInsets.all(40),
                child: Center(
                  child: Column(
                    children: [
                      const Icon(Icons.cloud_off_outlined, size: 40, color: ConduitColors.textMuted),
                      const SizedBox(height: 12),
                      Text(
                        _searchController.text.isNotEmpty
                            ? 'No swarms match "${_searchController.text}"'
                            : 'No fetchers in this status view',
                        style: const TextStyle(color: ConduitColors.textMuted, fontSize: 13),
                      ),
                    ],
                  ),
                ),
              )
                ],
              ),
            ),
            // Built lazily as they scroll into view; see _cardFor for why unchanged cards are
            // reused rather than rebuilt every second.
            SliverPadding(
              padding: const EdgeInsets.only(bottom: 24),
              sliver: SliverList.builder(
                itemCount: count,
                itemBuilder: (context, i) => _cardFor(filtered[i], open),
              ),
            ),
          ],
        ),
      ),
    ));
    });
  }

  /// Card widgets by torrent id, with the torrent object they were built from. The live feed
  /// replaces only torrents that changed, so an unchanged torrent is the same object as last
  /// time and gets back the same widget instance, which Flutter doesn't rebuild.
  final Map<String, (Object, bool, Widget)> _cards = {};

  void _openTorrent(String id) {
    if (_wide) {
      setState(() => _openId = id);
    } else {
      Navigator.push(context, MaterialPageRoute(builder: (_) => TorrentDetailScreen(compoundId: id)));
    }
  }

  Widget _cardFor(Torrent t, String? open) {
    final selected = t.compoundId == open;
    final cached = _cards[t.compoundId];
    if (cached != null && identical(cached.$1, t) && cached.$2 == selected) return cached.$3;
    final card = TorrentCard(
      key: ValueKey(t.compoundId),
      torrent: t,
      selected: selected,
      onTap: () => _openTorrent(t.compoundId),
    );
    if (_cards.length > 4000) {
      _cards.clear();
    }
    _cards[t.compoundId] = (t, selected, card);
    return card;
  }

  Widget _buildFilterChip(String label, String value, TorrentsProvider provider) {
    final isSelected = provider.selectedStatus == value;
    return Padding(
      padding: const EdgeInsets.only(right: 6),
      child: ChoiceChip(
        label: Text(label),
        selected: isSelected,
        onSelected: (_) => provider.setSelectedStatus(value),
        selectedColor: ConduitColors.brand.withValues(alpha: 0.2),
        backgroundColor: ConduitColors.surface,
        labelStyle: TextStyle(
          color: isSelected ? ConduitColors.brandLight : ConduitColors.textSecondary,
          fontSize: 11,
          fontWeight: isSelected ? FontWeight.bold : FontWeight.normal,
        ),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(8),
          side: BorderSide(
            color: isSelected ? ConduitColors.brand : ConduitColors.border,
          ),
        ),
      ),
    );
  }
}
