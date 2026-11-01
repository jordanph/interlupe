.PHONY: test lab docker pi fixtures

test:
	python3 -m unittest discover -s tests -v

lab:
	./test-sync.sh local

docker:
	./test-sync.sh docker

pi:
	BACKEND=gstreamer ./test-sync.sh pi

fixtures:
	python3 tools/media.py generate media
