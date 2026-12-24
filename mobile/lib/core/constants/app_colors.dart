import 'package:material_ui/material_ui.dart';

class ConduitColors {
  // Deep Backgrounds
  static const Color background = Color(0xFF020617);       // slate-950
  static const Color surface = Color(0xFF0F172A);          // slate-900
  static const Color card = Color(0xFF1E293B);             // slate-800
  static const Color cardElevated = Color(0xFF334155);     // slate-700
  static const Color border = Color(0x33475569);           // slate-600 / 20%
  static const Color borderSubtle = Color(0x1F334155);

  // Brand Accents
  static const Color brand = Color(0xFF0EA5E9);            // sky-500
  static const Color brandLight = Color(0xFF38BDF8);       // sky-400
  static const Color brandDark = Color(0xFF0284C7);        // sky-600
  static const Color brandSecondary = Color(0xFF3B82F6);   // blue-500
  static const Color brandAccent = Color(0xFF6366F1);      // indigo-500

  // Download is green and upload is blue everywhere, like the web app: the light steps for
  // text and icons, the stronger ones for chart lines.
  static const Color download = successLight;
  static const Color downloadLine = success;
  static const Color upload = brandLight;
  static const Color uploadLine = brand;

  // Semantic Status Colors
  static const Color success = Color(0xFF10B981);          // emerald-500
  static const Color successLight = Color(0xFF34D399);     // emerald-400
  static const Color successBg = Color(0x2610B981);

  static const Color warning = Color(0xFFF59E0B);          // amber-500
  static const Color warningLight = Color(0xFFFBBF24);     // amber-400
  static const Color warningBg = Color(0x26F59E0B);

  static const Color error = Color(0xFFF43F5E);            // rose-500
  static const Color errorLight = Color(0xFFFB7185);       // rose-400
  static const Color errorBg = Color(0x26F43F5E);

  static const Color purple = Color(0xFFA855F7);           // purple-500
  static const Color purpleLight = Color(0xFFC084FC);      // purple-400
  static const Color purpleBg = Color(0x26A855F7);

  // Text Hierarchy
  static const Color textPrimary = Color(0xFFF8FAFC);      // slate-50
  static const Color textSecondary = Color(0xFF94A3B8);    // slate-400
  static const Color textMuted = Color(0xFF64748B);        // slate-500
  static const Color textDark = Color(0xFF334155);         // slate-700
}
