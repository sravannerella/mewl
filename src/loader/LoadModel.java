import java.nio.file.Files;
import java.nio.file.Path;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;
import org.mule.runtime.api.dsl.DslResolvingContext;
import org.mule.runtime.api.meta.model.ExtensionModel;
import org.mule.runtime.extension.api.persistence.ExtensionModelJsonSerializer;
import org.mule.runtime.extension.api.loader.ExtensionModelLoadingRequest;
import org.mule.runtime.module.extension.internal.capability.xml.schema.DefaultExtensionSchemaGenerator;
import org.mule.runtime.module.extension.internal.loader.java.CraftedExtensionModelLoader;
import org.mule.runtime.module.extension.internal.loader.java.DefaultJavaExtensionModelLoader;

class LoadModel {
    public static void main(String[] args) throws Exception {
        var directory = Path.of(args[0]);
        var descriptors = Files.readAllLines(directory.resolve("connectors.tsv"));
        var empty = DslResolvingContext.getDefault(Set.of());
        var javaLoader = new DefaultJavaExtensionModelLoader();
        var craftedLoader = new CraftedExtensionModelLoader();
        var classes = Thread.currentThread().getContextClassLoader();
        Map<Integer, ExtensionModel> models = new LinkedHashMap<>();
        for (int index = 0; index < descriptors.size(); index++) {
            var descriptor = descriptors.get(index).split("\\t", -1);
            try {
                var request = ExtensionModelLoadingRequest.builder(classes, empty)
                    .addParameter("type", descriptor[0]).addParameter("version", descriptor[1]).build();
                var loader = descriptor[2].equals("crafted") ? craftedLoader : javaLoader;
                models.put(index, loader.loadExtensionModel(request));
            } catch (Exception | LinkageError error) {
                Files.writeString(directory.resolve(index + ".error"), error.toString());
            }
        }
        var context = DslResolvingContext.getDefault(Set.copyOf(models.values()));
        var serializer = new ExtensionModelJsonSerializer();
        var generator = new DefaultExtensionSchemaGenerator();
        for (var entry : models.entrySet()) {
            try {
                int index = entry.getKey();
                var model = entry.getValue();
                Files.writeString(directory.resolve(index + ".json"), serializer.serialize(model));
                Files.writeString(directory.resolve(index + ".xsd"), generator.generate(model, context));
            } catch (Exception | LinkageError error) {
                Files.writeString(directory.resolve(entry.getKey() + ".error"), error.toString());
            }
        }
    }
}
