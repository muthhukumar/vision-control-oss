PUBLISHER ?= $(HOME)/workspace/apk release manager/.venv/bin/apk-publisher

.PHONY: debug test publish
debug:
	./gradlew :app:assembleDebug -PnoBump
test:
	./gradlew test
publish:          ## Build a signed release and upload it to the Sefira server on :8095
	"$(PUBLISHER)" build-and-publish --release-notes "$(NOTES)"
