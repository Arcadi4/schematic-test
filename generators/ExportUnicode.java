// Headless, black-box Litematica exporter for the sign fixture.
//
// Usage:
//   ExportUnicode [--verify] <layout-file> <output-dir>
//
// Normal mode writes exactly one file: <output-dir>/unicode.litematic.
// --verify mode writes nothing and validates that file against the layout.
//
// Build/run classpath (all from the 1.19.4 Fabric HMCL profile):
//   client-intermediary.jar (minecraft-1.19.4-0.16.10)
//   litematica-fabric-1.19.4-0.14.7.jar
//   malilib-fabric-1.19.4-0.15.4.jar
//   every library jar listed in the profile's 1.19.4 Fabric.json
//
// The mod jars are distribution (intermediary-mapped) jars, so this source uses
// intermediary names. Named equivalents are noted at each declaration.

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.OptionalLong;

import com.mojang.serialization.Lifecycle;

import fi.dy.masa.litematica.schematic.LitematicaSchematic;
import fi.dy.masa.litematica.schematic.container.LitematicaBlockStateContainer;
import fi.dy.masa.litematica.selection.AreaSelection;
import fi.dy.masa.litematica.selection.Box;

import net.minecraft.class_1297;   // Entity
import net.minecraft.class_1657;   // PlayerEntity
import net.minecraft.class_1863;   // RecipeManager
import net.minecraft.class_1937;   // World
import net.minecraft.class_22;     // MapState
import net.minecraft.class_2246;   // Blocks
import net.minecraft.class_2338;   // BlockPos
import net.minecraft.class_2350;   // Direction
import net.minecraft.class_2370;   // SimpleRegistry
import net.minecraft.class_2378;   // Registry
import net.minecraft.class_2487;   // NbtCompound
import net.minecraft.class_2561;   // Text
import net.minecraft.class_2561.class_2562;   // Text.Serializer
import net.minecraft.class_2586;   // BlockEntity
import net.minecraft.class_2625;   // SignBlockEntity
import net.minecraft.class_2680;   // BlockState
import net.minecraft.class_269;    // Scoreboard
import net.minecraft.class_155;    // SharedConstants
import net.minecraft.class_2248;   // Block
import net.minecraft.class_2741;   // Properties
import net.minecraft.class_2966;   // Bootstrap
import net.minecraft.class_7923;   // Registries
import net.minecraft.class_5321;   // RegistryKey
import net.minecraft.class_7887;   // BuiltinRegistries
import net.minecraft.class_2874;   // DimensionType
import net.minecraft.class_2960;   // Identifier
import net.minecraft.class_3414;   // SoundEvent
import net.minecraft.class_3419;   // SoundCategory
import net.minecraft.class_5455;   // DynamicRegistryManager
import net.minecraft.class_5577;   // EntityLookup
import net.minecraft.class_6862;   // TagKey
import net.minecraft.class_6880;   // RegistryEntry
import net.minecraft.class_7924;   // RegistryKeys

public final class ExportUnicode {
    private static final String NAME = "Unicode";
    private static final String FILE_BASE = "unicode";
    private static final String FILE_NAME = FILE_BASE + ".litematic";
    private static final int COLUMNS = 8;
    private static final int LINES_PER_SIGN = 4;

    private static final class_2338 ORIGIN = new class_2338(0, 0, 0);
    private static final String[] TEXT_KEYS = {"Text1", "Text2", "Text3", "Text4"};

    private ExportUnicode() {
    }

    public static void main(String[] args) {
        try {
            class_155.method_36208(); // SharedConstants.createGameVersion()
            class_2966.method_12851(); // Bootstrap.initialize()
            boolean verify = args.length > 0 && "--verify".equals(args[0]);
            int offset = verify ? 1 : 0;
            if (args.length != offset + 2) {
                throw new IllegalArgumentException(
                        "usage: ExportUnicode [--verify] <layout-file> <output-dir>");
            }
            Path layout = Path.of(args[offset]).toAbsolutePath().normalize();
            Path output = Path.of(args[offset + 1]).toAbsolutePath().normalize();
            List<Sign> signs = readLayout(layout);
            if (verify) {
                verify(signs, output);
            } else {
                export(signs, output);
            }
        } catch (Exception e) {
            System.err.println("ExportUnicode: " + e.getMessage());
            e.printStackTrace(System.err);
            System.exit(1);
        }
    }

    private static void export(List<Sign> signs, Path output) throws Exception {
        MemoryWorld world = new MemoryWorld();
        class_2680 supportState = block("oak_planks").method_9564();
        class_2680 signState = signState();

        for (Sign sign : signs) {
            class_2338 backing = new class_2338(sign.x, sign.y, 0);
            world.put(backing, supportState, null);
            class_2338 position = new class_2338(sign.x, sign.y, 1);
            world.put(position, signState, newSign(position, signState, sign.lines));
        }

        AreaSelection selection = new AreaSelection();
        selection.setName(NAME);
        selection.setExplicitOrigin(ORIGIN);
        int rows = (signs.size() + COLUMNS - 1) / COLUMNS;
        class_2338 maximum = new class_2338(COLUMNS - 1, rows - 1, 1);
        selection.addSubRegionBox(new Box(ORIGIN, maximum, NAME), true);

        LitematicaSchematic schematic = LitematicaSchematic.createFromWorld(
                world,
                selection,
                new LitematicaSchematic.SchematicSaveInfo(false, true, true, false),
                "litematica",
                message -> {
                    throw new IllegalStateException("Litematica: " + message);
                });
        if (schematic == null) {
            throw new IllegalStateException("Litematica createFromWorld returned null");
        }
        Files.createDirectories(output);
        if (!schematic.writeToFile(output.toFile(), FILE_BASE, false)) {
            throw new IllegalStateException("Litematica writeToFile failed for "
                    + output.resolve(FILE_NAME));
        }
        System.out.println("wrote " + output.resolve(FILE_NAME) + " (" + signs.size() + " signs)");
    }

    private static class_2625 newSign(class_2338 pos, class_2680 state, String[] lines) {
        class_2625 sign = new class_2625(pos, state);
        for (int row = 0; row < LINES_PER_SIGN; row++) {
            sign.method_11299(row, class_2561.method_43470(lines[row])); // setTextOnRow
        }
        return sign;
    }

    private static class_2248 block(String path) {
        class_2248 value = class_7923.field_41175.method_10223(new class_2960("minecraft", path));
        if (value == null) {
            throw new IllegalStateException("unknown block minecraft:" + path);
        }
        return value;
    }

    private static class_2680 signState() {
        return block("oak_wall_sign").method_9564()
                .method_11657(class_2741.field_12481, class_2350.field_11035);
    }

    private static void verify(List<Sign> signs, Path output) throws Exception {
        LitematicaSchematic schematic = LitematicaSchematic.createFromFile(output.toFile(), FILE_BASE);
        if (schematic == null) {
            throw new IllegalStateException("cannot read " + output.resolve(FILE_NAME));
        }
        Map<String, class_2338> areas = schematic.getAreaPositions();
        if (areas.size() != 1) {
            throw new IllegalStateException("expected one sub-region, got " + areas.size());
        }
        String region = areas.keySet().iterator().next();
        Map<class_2338, class_2487> tileEntities = schematic.getBlockEntityMapForRegion(region);
        LitematicaBlockStateContainer blocks = schematic.getSubRegionContainer(region);
        if (tileEntities == null || blocks == null) {
            throw new IllegalStateException("schematic is missing region data for " + region);
        }
        if (tileEntities.size() != signs.size()) {
            throw new IllegalStateException("expected " + signs.size()
                    + " block entities, got " + tileEntities.size());
        }

        for (Sign sign : signs) {
            class_2338 position = new class_2338(sign.x, sign.y, 1);
            class_2487 nbt = tileEntities.get(position);
            if (nbt == null) {
                throw new IllegalStateException("missing sign at " + position);
            }
            for (int row = 0; row < LINES_PER_SIGN; row++) {
                String expected = class_2562.method_10867(
                        class_2561.method_43470(sign.lines[row]));
                String actual = nbt.method_10558(TEXT_KEYS[row]);
                if (!expected.equals(actual)) {
                    throw new IllegalStateException("sign at " + position + " row " + row
                            + ": expected " + expected + ", got " + actual);
                }
            }
            class_2680 backingState = blocks.get(sign.x, sign.y, 0);
            class_2680 signState = blocks.get(sign.x, sign.y, 1);
            if (!block("oak_planks").method_9564().equals(backingState)) {
                throw new IllegalStateException("unexpected backing block at "
                        + new class_2338(sign.x, sign.y, 0) + ": " + backingState);
            }
            if (!signState().equals(signState)) {
                throw new IllegalStateException("unexpected sign block at " + position
                        + ": " + signState);
            }
        }
        System.out.println("verified " + signs.size() + " signs in " + output.resolve(FILE_NAME));
    }

    private static List<Sign> readLayout(Path file) throws Exception {
        List<String> lines = Files.readAllLines(file, StandardCharsets.UTF_8);
        if (lines.isEmpty() || lines.size() % LINES_PER_SIGN != 0) {
            throw new IllegalArgumentException("layout must contain a positive multiple of 4 lines");
        }
        int count = lines.size() / LINES_PER_SIGN;
        int rows = (count + COLUMNS - 1) / COLUMNS;
        List<Sign> signs = new ArrayList<>(count);
        for (int i = 0; i < count; i++) {
            String[] text = new String[LINES_PER_SIGN];
            for (int row = 0; row < LINES_PER_SIGN; row++) {
                text[row] = lines.get(i * LINES_PER_SIGN + row);
            }
            signs.add(new Sign(i % COLUMNS, rows - 1 - i / COLUMNS, text));
        }
        return signs;
    }

    private record Sign(int x, int y, String[] lines) {
    }

    /**
     * Minimal in-memory {@code World} (class_1937). Only the two read paths used by
     * Litematica's createFromWorld are backed by data: getBlockState (method_8320)
     * and getBlockEntity (method_8321). No client, chunk manager or jar patching.
     */
    private static final class MemoryWorld extends net.minecraft.class_1937 {
        private final Map<class_2338, class_2680> states = new HashMap<>();
        private final Map<class_2338, class_2586> entities = new HashMap<>();

        MemoryWorld() {
            super(null, class_1937.field_25179, dynamicRegistries(),
                    dimensionTypeEntry(), () -> null, false, false, 0L, 0);
        }

        void put(class_2338 pos, class_2680 state, class_2586 entity) {
            states.put(pos, state);
            if (entity != null) {
                entities.put(pos, entity);
            }
        }

        @Override
        public class_2680 method_8320(class_2338 pos) {
            class_2680 state = states.get(pos);
            return state != null ? state : class_2246.field_10124.method_9564(); // AIR
        }

        @Override
        public class_2586 method_8321(class_2338 pos) {
            return entities.get(pos);
        }

        @Override
        public String method_31419() {
            return NAME;
        }

        @Override
        public void method_8413(class_2338 pos, class_2680 oldState, class_2680 state, int flags) {
            throw unsupported("method_8413");
        }

        @Override
        public void method_8465(class_1657 player, double x, double y, double z,
                class_6880<class_3414> sound, class_3419 category, float volume, float pitch,
                long seed) {
            throw unsupported("method_8465");
        }

        @Override
        public void method_8449(class_1657 player, class_1297 entity,
                class_6880<class_3414> sound, class_3419 category, float volume, float pitch,
                long seed) {
            throw unsupported("method_8449");
        }

        @Override
        public class_1297 method_8469(int id) {
            throw unsupported("method_8469");
        }

        @Override
        public class_22 method_17891(String name) {
            throw unsupported("method_17891");
        }

        @Override
        public void method_17890(String name, class_22 state) {
            throw unsupported("method_17890");
        }

        @Override
        public int method_17889() {
            throw unsupported("method_17889");
        }

        @Override
        public void method_8517(int sectionY, class_2338 pos, int flags) {
            throw unsupported("method_8517");
        }

        @Override
        public class_269 method_8428() {
            throw unsupported("method_8428");
        }

        @Override
        public class_1863 method_8433() {
            throw unsupported("method_8433");
        }

        @Override
        protected class_5577<class_1297> method_31592() {
            throw unsupported("method_31592");
        }

        @Override
        public net.minecraft.class_6756<net.minecraft.class_2248> method_8397() {
            throw unsupported("method_8397");
        }

        @Override
        public net.minecraft.class_6756<net.minecraft.class_3611> method_8405() {
            throw unsupported("method_8405");
        }

        @Override
        public net.minecraft.class_2802 method_8398() {
            throw unsupported("method_8398");
        }

        @Override
        public void method_8444(net.minecraft.class_1657 player, int id,
                net.minecraft.class_2338 pos, int flags) {
            throw unsupported("method_8444");
        }

        @Override
        public void method_32888(net.minecraft.class_5712 source, net.minecraft.class_243 pos,
                net.minecraft.class_5712.class_7397 type) {
            throw unsupported("method_32888");
        }

        @Override
        public java.util.List<? extends net.minecraft.class_1657> method_18456() {
            throw unsupported("method_18456");
        }

        @Override
        public boolean method_8393(int x, int z) {
            throw unsupported("method_8393");
        }

        @Override
        public net.minecraft.class_6880<net.minecraft.class_1959> method_22387(int x, int y, int z) {
            throw unsupported("method_22387");
        }

        @Override
        public net.minecraft.class_7699 method_45162() {
            throw unsupported("method_45162");
        }

        @Override
        public float method_24852(net.minecraft.class_2350 facing, boolean flag) {
            throw unsupported("method_24852");
        }

        @Override
        public int method_23752(net.minecraft.class_2338 pos, net.minecraft.class_6539 shape) {
            throw unsupported("method_23752");
        }

        @Override
        public java.util.List<net.minecraft.class_265> method_20743(
                net.minecraft.class_1297 entity, net.minecraft.class_238 box) {
            throw unsupported("method_20743");
        }

        @Override
        public <T extends net.minecraft.class_2586> java.util.Optional<T> method_35230(
                net.minecraft.class_2338 pos, net.minecraft.class_2591<T> type) {
            throw unsupported("method_35230");
        }

        @Override
        public net.minecraft.class_2338 method_8598(net.minecraft.class_2902.class_2903 type,
                net.minecraft.class_2338 pos) {
            throw unsupported("method_8598");
        }

        @Override
        public net.minecraft.class_6880<net.minecraft.class_1959> method_16359(int x, int y, int z) {
            throw unsupported("method_16359");
        }

        @Override
        public int method_31605() {
            throw unsupported("method_31605");
        }

        @Override
        public int method_31607() {
            throw unsupported("method_31607");
        }

        private static UnsupportedOperationException unsupported(String name) {
            return new UnsupportedOperationException(name + " is not supported in the export world");
        }

        private static class_5455 dynamicRegistries() {
            var builtins = class_7887.method_46817();
            var key = class_7924.field_42534;
            var types = new class_2370<>(key, Lifecycle.stable());
            builtins.method_46762(key).method_42017()
                    .forEach(entry -> class_2378.method_47984(
                            types, entry.method_40237(), entry.comp_349()));
            return new class_5455.class_6891(java.util.List.of(types.method_40276()));
        }

        private static class_6880<class_2874> dimensionTypeEntry() {
            var builtins = class_7887.method_46817();
            var overworld = class_5321.method_29179(class_7924.field_41241,
                    new class_2960("minecraft", "overworld"));
            return builtins.method_46762(class_7924.field_41241).method_46747(overworld);
        }
    }
}
